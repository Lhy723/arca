//! In-process search and catalog-build benchmark for the real provider and
//! grouping APIs.
//!
//! `cargo run -p xtask -- bench-search` measures Arca's provider-to-catalog path
//! without a GUI, subprocesses or network access. A deterministic fixture
//! implements [`PackageProvider`] over 5000 synthetic packages spread across
//! WinGet, Scoop and Microsoft Store. Each case runs one warmup followed by
//! five timed runs; the table reports median and maximum wall time.
//!
//! Measured cases:
//! - **cold merged search**: the first `search` on fresh fixture providers for a
//!   three-letter query, followed by the same reference deduplication and
//!   [`IdentityRegistry::group`] merge the application uses.
//! - **warm repeat**: the same merged search repeated on warmed providers.
//! - **cached search**: writing the whole fixture catalog into a
//!   [`CatalogStore`](arca_storage::CatalogStore), loading it again and reading
//!   the cached result back, i.e. the path the app takes when a repeated query
//!   is answered from disk.
//! - **catalog build**: enumerating every provider into an in-memory
//!   `Vec<CatalogApp>` and grouping it. The trait offers no enumeration method,
//!   so the benchmark uses the widest call it has, `search("", usize::MAX)`;
//!   the fixture treats an empty query as "all packages", matching
//!   `arca_core::fake::FakeProvider`.
//!
//! Ceilings are enforced on the median: cold merged search must not exceed
//! 250 ms and catalog build must not exceed 1500 ms. A breach prints the table
//! and exits non-zero.

use std::fmt::Write as _;
use std::hint::black_box;
use std::time::Instant;

use arca_storage::{CatalogCache, CatalogStore};

use arca_core::{
    AvailableUpdate, CanonicalKey, CatalogApp, CatalogDetails, IdentityRegistry, InstallScope,
    InstalledInstance, PackageId, PackageProvider, PackageRef, ProviderCapabilities, ProviderError,
    ProviderHealth, ProviderKind, ProviderResult, SourceId,
};

const WINGET_PACKAGES: usize = 2400;
const SCOOP_PACKAGES: usize = 1800;
const MSSTORE_PACKAGES: usize = 800;

/// Total fixture size. Only the tests assert it directly; the bench derives its
/// counts from the three per-provider constants above.
#[cfg(test)]
const PACKAGE_COUNT: usize = WINGET_PACKAGES + SCOOP_PACKAGES + MSSTORE_PACKAGES;

/// Number of fixture packages per provider that are mapped together across
/// sources so the grouping merge path is actually exercised.
const SHARED_MAPPINGS: usize = 64;

const SEARCH_QUERY: &str = "git";
/// Per-source result cap used by the application catalog search.
const SEARCH_LIMIT: usize = 200;

const WARMUP_RUNS: usize = 1;
const TIMED_RUNS: usize = 5;

const CACHE_SAVE_CEILING_MS: f64 = 400.0;
const CACHE_LOAD_CEILING_MS: f64 = 400.0;
const CACHE_LOOKUP_CEILING_MS: f64 = 50.0;
const COLD_SEARCH_CEILING_MS: f64 = 250.0;
const CATALOG_BUILD_CEILING_MS: f64 = 1500.0;

const VENDORS: [&str; 16] = [
    "Contoso",
    "Fabrikam",
    "Northwind",
    "AdventureWorks",
    "Tailspin",
    "Litware",
    "Wingtip",
    "Proseware",
    "Lucerne",
    "Coho",
    "Woodgrove",
    "Alpine",
    "BlueYonder",
    "MargieTravel",
    "TreyResearch",
    "Datum",
];

const PRODUCTS: [&str; 24] = [
    "Git", "Terminal", "Editor", "Player", "Studio", "Toolkit", "Runtime", "Driver", "Viewer",
    "Manager", "Sync", "Scanner", "CLI", "SDK", "Notes", "Mail", "Browser", "Archive", "Remote",
    "Monitor", "Deploy", "Backup", "Canvas", "Docs",
];

const WINGET_VARIANTS: [(&str, &str); 7] = [
    ("", ""),
    ("CLI", " CLI"),
    ("Studio", " Studio"),
    ("Lite", " Lite"),
    ("Pro", " Pro"),
    ("2026", " 2026"),
    ("Tools", " Tools"),
];

const SCOOP_BUCKETS: [&str; 6] = ["main", "extras", "games", "versions", "nerd-fonts", "java"];

const SCOOP_VARIANTS: [(&str, &str); 13] = [
    ("", ""),
    ("-cli", " CLI"),
    ("-lite", " Lite"),
    ("-pro", " Pro"),
    ("-studio", " Studio"),
    ("-portable", " Portable"),
    ("-nightly", " Nightly"),
    ("-beta", " Beta"),
    ("-classic", " Classic"),
    ("-2026", " 2026"),
    ("-x64", " x64"),
    ("-arm64", " ARM64"),
    ("-min", " Min"),
];

const STORE_VARIANTS: [(&str, &str); 3] = [("", ""), (" Preview", " Preview"), (" Beta", " Beta")];

const STORE_PREFIXES: [&str; 4] = ["9NBLGGH", "9WZDNCR", "9MSKJ7P", "9N4WGH0"];

const LICENSES: [&str; 4] = ["MIT", "Apache-2.0", "BSD-3-Clause", "GPL-3.0-only"];

/// Deterministic linear congruential generator; no external RNG dependency.
#[derive(Clone, Debug)]
struct Lcg {
    state: u64,
}

impl Lcg {
    const fn new(seed: u64) -> Self {
        Self { state: seed }
    }

    fn next(&mut self) -> u64 {
        self.state = self
            .state
            .wrapping_mul(6364136223846793005)
            .wrapping_add(1442695040888963407);
        self.state
    }

    fn below(&mut self, upper: usize) -> usize {
        if upper <= 1 {
            return 0;
        }
        ((self.next() >> 32) as usize) % upper
    }
}

fn version_from(lcg: &mut Lcg, segments: usize) -> String {
    let mut version = String::new();
    let first = 1 + lcg.below(9);
    let second = lcg.below(30);
    let third = lcg.below(100);
    let fourth = lcg.below(20);
    let _ = write!(version, "{first}.{second}.{third}");
    if segments > 3 {
        let _ = write!(version, ".{fourth}");
    }
    version
}

fn fake_sha256(lcg: &mut Lcg) -> String {
    let mut hash = String::with_capacity(64);
    for _ in 0..4 {
        let word = lcg.next();
        let _ = write!(hash, "{word:016x}");
    }
    hash
}

fn base36(mut value: usize) -> String {
    const DIGITS: &[u8; 36] = b"0123456789ABCDEFGHIJKLMNOPQRSTUVWXYZ";
    let mut reversed = [b'0'; 5];
    for slot in &mut reversed {
        let digit = value % DIGITS.len();
        *slot = DIGITS.get(digit).copied().unwrap_or(b'0');
        value /= DIGITS.len();
    }
    reversed.reverse();
    String::from_utf8_lossy(&reversed).into_owned()
}

fn store_product_id(index: usize, lcg: &mut Lcg) -> String {
    let prefix_index = lcg.below(STORE_PREFIXES.len());
    let prefix = STORE_PREFIXES
        .get(prefix_index)
        .copied()
        .unwrap_or("9NBLGGH");
    format!("{prefix}{}", base36(index))
}

#[derive(Debug)]
struct FixtureData {
    winget: Vec<CatalogDetails>,
    scoop: Vec<CatalogDetails>,
    msstore: Vec<CatalogDetails>,
}

impl FixtureData {
    fn generate() -> Result<Self, String> {
        let mut lcg = Lcg::new(0x9E37_79B9_7F4A_7C15);
        let winget = generate_winget(&mut lcg)?;
        let scoop = generate_scoop(&mut lcg)?;
        let msstore = generate_msstore(&mut lcg)?;
        Ok(Self {
            winget,
            scoop,
            msstore,
        })
    }

    fn total(&self) -> usize {
        self.winget.len() + self.scoop.len() + self.msstore.len()
    }
}

fn generate_winget(lcg: &mut Lcg) -> Result<Vec<CatalogDetails>, String> {
    let source =
        SourceId::new("winget").map_err(|error| format!("fixture source rejected: {error}"))?;
    let combo_count = VENDORS.len() * PRODUCTS.len();
    let mut packages = Vec::with_capacity(WINGET_PACKAGES);
    for index in 0..WINGET_PACKAGES {
        let vendor = VENDORS
            .get(index % VENDORS.len())
            .copied()
            .unwrap_or("Contoso");
        let product = PRODUCTS
            .get((index / VENDORS.len()) % PRODUCTS.len())
            .copied()
            .unwrap_or("Git");
        let variant = WINGET_VARIANTS
            .get(index / combo_count)
            .copied()
            .ok_or_else(|| format!("fixture winget variant out of range at {index}"))?;
        let (id_suffix, name_suffix) = variant;
        let package_id = PackageId::new(format!("{vendor}.{product}{id_suffix}"))
            .map_err(|error| format!("fixture package id rejected: {error}"))?;
        let package = PackageRef::new(ProviderKind::Winget, source.clone(), package_id);
        let name = format!("{vendor} {product}{name_suffix}");
        let publisher = vendor.to_owned();
        let license = LICENSES
            .get(lcg.below(LICENSES.len()))
            .copied()
            .unwrap_or("MIT")
            .to_owned();
        let version = version_from(lcg, 4);
        let homepage = format!("https://example.invalid/winget/{vendor}/{product}");
        let description = format!("{vendor} {product} package for Windows");
        let installer_sha256 = fake_sha256(lcg);
        packages.push(CatalogDetails {
            package,
            name,
            version: Some(version),
            publisher: Some(publisher),
            description: Some(description),
            homepage: Some(homepage),
            license: Some(license),
            installer_sha256: Some(installer_sha256),
            store_product_id: None,
            pricing: None,
            category: None,
            terms_url: None,
        });
    }
    Ok(packages)
}

fn generate_scoop(lcg: &mut Lcg) -> Result<Vec<CatalogDetails>, String> {
    let combo_count = SCOOP_BUCKETS.len() * PRODUCTS.len();
    let mut packages = Vec::with_capacity(SCOOP_PACKAGES);
    for index in 0..SCOOP_PACKAGES {
        let bucket = SCOOP_BUCKETS
            .get(index % SCOOP_BUCKETS.len())
            .copied()
            .ok_or_else(|| format!("fixture scoop bucket out of range at {index}"))?;
        let source =
            SourceId::new(bucket).map_err(|error| format!("fixture source rejected: {error}"))?;
        let product = PRODUCTS
            .get((index / SCOOP_BUCKETS.len()) % PRODUCTS.len())
            .copied()
            .unwrap_or("Git");
        let variant = SCOOP_VARIANTS
            .get(index / combo_count)
            .copied()
            .ok_or_else(|| format!("fixture scoop variant out of range at {index}"))?;
        let (id_suffix, name_suffix) = variant;
        let slug = product.to_ascii_lowercase();
        let package_id = PackageId::new(format!("{slug}{id_suffix}"))
            .map_err(|error| format!("fixture package id rejected: {error}"))?;
        let package = PackageRef::new(ProviderKind::Scoop, source, package_id);
        let name = format!("{product}{name_suffix}");
        let license = LICENSES
            .get(lcg.below(LICENSES.len()))
            .copied()
            .unwrap_or("MIT")
            .to_owned();
        let version = version_from(lcg, 3);
        let homepage = format!("https://example.invalid/scoop/{slug}");
        let description = format!("{product} manifest from the {bucket} bucket");
        packages.push(CatalogDetails {
            package,
            name,
            version: Some(version),
            publisher: None,
            description: Some(description),
            homepage: Some(homepage),
            license: Some(license),
            installer_sha256: Some(fake_sha256(lcg)),
            store_product_id: None,
            pricing: None,
            category: None,
            terms_url: None,
        });
    }
    Ok(packages)
}

fn generate_msstore(lcg: &mut Lcg) -> Result<Vec<CatalogDetails>, String> {
    let source =
        SourceId::new("msstore").map_err(|error| format!("fixture source rejected: {error}"))?;
    let combo_count = VENDORS.len() * PRODUCTS.len();
    let mut packages = Vec::with_capacity(MSSTORE_PACKAGES);
    for index in 0..MSSTORE_PACKAGES {
        let vendor = VENDORS
            .get(index % VENDORS.len())
            .copied()
            .unwrap_or("Contoso");
        let product = PRODUCTS
            .get((index / VENDORS.len()) % PRODUCTS.len())
            .copied()
            .unwrap_or("Git");
        let variant = STORE_VARIANTS
            .get(index / combo_count)
            .copied()
            .ok_or_else(|| format!("fixture store variant out of range at {index}"))?;
        let (_, name_suffix) = variant;
        let id_text = store_product_id(index, lcg);
        let package_id = PackageId::new(id_text.clone())
            .map_err(|error| format!("fixture package id rejected: {error}"))?;
        let package = PackageRef::new(ProviderKind::MsStore, source.clone(), package_id);
        let name = format!("{vendor} {product}{name_suffix}");
        let publisher = vendor.to_owned();
        let description = format!("{vendor} {product} from the Microsoft Store");
        packages.push(CatalogDetails {
            package,
            name,
            version: None,
            publisher: Some(publisher),
            description: Some(description),
            homepage: None,
            license: None,
            installer_sha256: None,
            store_product_id: Some(id_text),
            pricing: None,
            category: None,
            terms_url: None,
        });
    }
    Ok(packages)
}

/// Deterministic fixture provider over the real [`PackageProvider`] port.
#[derive(Debug)]
struct FixtureProvider<'a> {
    kind: ProviderKind,
    health_version: &'static str,
    catalog: &'a [CatalogDetails],
}

impl<'a> FixtureProvider<'a> {
    fn new(kind: ProviderKind, catalog: &'a [CatalogDetails]) -> Self {
        let health_version = match kind {
            ProviderKind::Winget => "winget-fixture-1.0",
            ProviderKind::Scoop => "scoop-fixture-1.0",
            ProviderKind::MsStore => "msstore-fixture-1.0",
        };
        Self {
            kind,
            health_version,
            catalog,
        }
    }
}

impl PackageProvider for FixtureProvider<'_> {
    fn kind(&self) -> ProviderKind {
        self.kind
    }

    fn capabilities(&self) -> ProviderCapabilities {
        ProviderCapabilities::read_only()
    }

    fn health(&self) -> ProviderResult<ProviderHealth> {
        Ok(ProviderHealth::Ready {
            version: Some(self.health_version.to_owned()),
        })
    }

    fn search(&self, query: &str, limit: usize) -> ProviderResult<Vec<CatalogApp>> {
        if limit == 0 {
            return Ok(Vec::new());
        }
        let capacity = limit.min(self.catalog.len());
        let mut apps = Vec::with_capacity(capacity);
        let needle = query.trim().to_lowercase();
        for details in self.catalog {
            if !needle.is_empty()
                && !details.name.to_lowercase().contains(&needle)
                && !details.package.id.as_str().to_lowercase().contains(&needle)
            {
                continue;
            }
            let mut app = CatalogApp::new(details.name.clone(), vec![details.package.clone()])
                .map_err(|_| ProviderError::InvalidOutput {
                    reason: "fixture entry has no package reference".to_owned(),
                })?;
            if let Some(description) = &details.description {
                app = app.with_summary(description.clone());
            }
            if let Some(version) = &details.version {
                app = app.with_version(version.clone());
            }
            apps.push(app);
            if apps.len() == limit {
                break;
            }
        }
        Ok(apps)
    }

    fn details(&self, package: &PackageRef) -> ProviderResult<CatalogDetails> {
        if package.provider != self.kind {
            return Err(ProviderError::Unsupported {
                operation: "details for a package from another provider",
            });
        }
        self.catalog
            .iter()
            .find(|details| &details.package == package)
            .cloned()
            .ok_or(ProviderError::NotFound)
    }

    fn installed(&self) -> ProviderResult<Vec<InstalledInstance>> {
        Ok(Vec::new())
    }

    fn updates(&self) -> ProviderResult<Vec<AvailableUpdate>> {
        Ok(Vec::new())
    }

    fn install(
        &self,
        _package: &PackageRef,
        _version: Option<&str>,
        _scope: InstallScope,
    ) -> ProviderResult<()> {
        Err(ProviderError::Unsupported {
            operation: "install",
        })
    }

    fn update(
        &self,
        _package: &PackageRef,
        _version: Option<&str>,
        _scope: InstallScope,
    ) -> ProviderResult<()> {
        Err(ProviderError::Unsupported {
            operation: "update",
        })
    }

    fn uninstall(&self, _package: &PackageRef, _scope: InstallScope) -> ProviderResult<()> {
        Err(ProviderError::Unsupported {
            operation: "uninstall",
        })
    }
}

fn providers(data: &FixtureData) -> [FixtureProvider<'_>; 3] {
    [
        FixtureProvider::new(ProviderKind::Winget, &data.winget),
        FixtureProvider::new(ProviderKind::Scoop, &data.scoop),
        FixtureProvider::new(ProviderKind::MsStore, &data.msstore),
    ]
}

fn fixture_registry(data: &FixtureData) -> Result<IdentityRegistry, String> {
    const MAPPING_VERSION: u32 = 1;
    let mut registry = IdentityRegistry::new(MAPPING_VERSION);
    let shared = SHARED_MAPPINGS
        .min(data.winget.len())
        .min(data.scoop.len())
        .min(data.msstore.len());
    for index in 0..shared {
        let canonical = CanonicalKey::new(format!("fixture.shared.{index}"))
            .map_err(|error| format!("fixture canonical key rejected: {error}"))?;
        let display_name = data.winget.get(index).map(|details| details.name.clone());
        let packages = [
            data.winget.get(index),
            data.scoop.get(index),
            data.msstore.get(index),
        ];
        for details in packages.into_iter().flatten() {
            registry
                .add_bundled(
                    canonical.clone(),
                    display_name.clone(),
                    details.package.clone(),
                )
                .map_err(|error| format!("fixture mapping rejected: {error}"))?;
        }
    }
    Ok(registry)
}

#[derive(Debug)]
struct SearchOutcome {
    provider_hits: usize,
    apps: Vec<CatalogApp>,
}

fn push_unique(apps: &mut Vec<CatalogApp>, incoming: Vec<CatalogApp>) {
    for app in incoming {
        if !apps.iter().any(|held| held.refs() == app.refs()) {
            apps.push(app);
        }
    }
}

fn merged_search(
    providers: &[FixtureProvider<'_>],
    registry: &IdentityRegistry,
    query: &str,
) -> Result<SearchOutcome, String> {
    let results: Vec<ProviderResult<Vec<CatalogApp>>> = std::thread::scope(|scope| {
        let handles: Vec<_> = providers
            .iter()
            .map(|provider| scope.spawn(move || provider.search(query, SEARCH_LIMIT)))
            .collect();
        handles
            .into_iter()
            .map(|handle| {
                handle.join().unwrap_or_else(|_| {
                    Err(ProviderError::Unavailable {
                        reason: "fixture search stopped unexpectedly".to_owned(),
                    })
                })
            })
            .collect()
    });

    let mut apps = Vec::new();
    let mut provider_hits = 0;
    for result in results {
        let found = result.map_err(|error| format!("fixture search failed: {error}"))?;
        provider_hits += found.len();
        push_unique(&mut apps, found);
    }
    let apps = registry.group(apps);
    Ok(SearchOutcome {
        provider_hits,
        apps,
    })
}

#[derive(Debug)]
struct CatalogBuildOutcome {
    package_count: usize,
    apps: Vec<CatalogApp>,
}

fn build_catalog(
    providers: &[FixtureProvider<'_>],
    registry: &IdentityRegistry,
) -> Result<CatalogBuildOutcome, String> {
    let mut apps = Vec::new();
    let mut package_count = 0;
    for provider in providers {
        let found = provider
            .search("", usize::MAX)
            .map_err(|error| format!("fixture enumeration failed: {error}"))?;
        package_count += found.len();
        push_unique(&mut apps, found);
    }
    let apps = registry.group(apps);
    Ok(CatalogBuildOutcome {
        package_count,
        apps,
    })
}

fn elapsed_ms(started: Instant) -> f64 {
    started.elapsed().as_secs_f64() * 1000.0
}

fn median(samples: &mut [f64]) -> Result<f64, String> {
    if samples.is_empty() {
        return Err(String::from("no benchmark samples"));
    }
    samples.sort_by(f64::total_cmp);
    let middle = samples.len() / 2;
    if samples.len().is_multiple_of(2) {
        let lower = samples
            .get(middle.saturating_sub(1))
            .copied()
            .ok_or_else(|| String::from("no lower median sample"))?;
        let upper = samples
            .get(middle)
            .copied()
            .ok_or_else(|| String::from("no upper median sample"))?;
        Ok((lower + upper) / 2.0)
    } else {
        samples
            .get(middle)
            .copied()
            .ok_or_else(|| String::from("no median sample"))
    }
}

#[derive(Debug)]
struct Measured<T> {
    median_ms: f64,
    max_ms: f64,
    last: T,
}

fn measure<T, F>(mut run: F) -> Result<Measured<T>, String>
where
    F: FnMut() -> Result<T, String>,
{
    for _ in 0..WARMUP_RUNS {
        let outcome = run()?;
        let _ = black_box(outcome);
    }

    let mut samples = Vec::with_capacity(TIMED_RUNS);
    let mut last = None;
    for _ in 0..TIMED_RUNS {
        let started = Instant::now();
        let outcome = run()?;
        let elapsed = elapsed_ms(started);
        let outcome = black_box(outcome);
        samples.push(elapsed);
        last = Some(outcome);
    }
    let max_ms = samples.iter().copied().fold(0.0_f64, f64::max);
    let median_ms = median(&mut samples)?;
    let last = last.ok_or_else(|| String::from("no timed runs completed"))?;
    Ok(Measured {
        median_ms,
        max_ms,
        last,
    })
}

#[derive(Debug)]
struct Row {
    case: &'static str,
    median_ms: f64,
    max_ms: f64,
    items: String,
}

fn ceiling_violations(cold_search_median_ms: f64, catalog_build_median_ms: f64) -> Vec<String> {
    let mut violations = Vec::new();
    if cold_search_median_ms > COLD_SEARCH_CEILING_MS {
        violations.push(format!(
            "cold merged search median {cold_search_median_ms:.3} ms exceeds {COLD_SEARCH_CEILING_MS:.0} ms"
        ));
    }
    if catalog_build_median_ms > CATALOG_BUILD_CEILING_MS {
        violations.push(format!(
            "catalog build median {catalog_build_median_ms:.3} ms exceeds {CATALOG_BUILD_CEILING_MS:.0} ms"
        ));
    }
    violations
}

/// Runs the `bench-search` command, prints the timing table and fails when a
/// ceiling is exceeded.
pub fn run() -> Result<(), String> {
    let data = FixtureData::generate()?;
    let registry = fixture_registry(&data)?;

    let cold = measure(|| {
        let fresh = providers(&data);
        merged_search(&fresh, &registry, SEARCH_QUERY)
    })?;

    let warm_providers = providers(&data);
    let warm = measure(|| merged_search(&warm_providers, &registry, SEARCH_QUERY))?;

    let build_providers = providers(&data);
    let build = measure(|| build_catalog(&build_providers, &registry))?;

    let rows = [
        Row {
            case: "cold merged search",
            median_ms: cold.median_ms,
            max_ms: cold.max_ms,
            items: format!(
                "{} hits -> {} apps",
                cold.last.provider_hits,
                cold.last.apps.len()
            ),
        },
        Row {
            case: "warm repeat",
            median_ms: warm.median_ms,
            max_ms: warm.max_ms,
            items: format!(
                "{} hits -> {} apps",
                warm.last.provider_hits,
                warm.last.apps.len()
            ),
        },
        Row {
            case: "catalog build",
            median_ms: build.median_ms,
            max_ms: build.max_ms,
            items: format!(
                "{} packages -> {} apps",
                build.last.package_count,
                build.last.apps.len()
            ),
        },
    ];

    println!(
        "search benchmark: {} packages (winget {}, scoop {}, msstore {}), query {SEARCH_QUERY:?}, limit {SEARCH_LIMIT}/source; median of {TIMED_RUNS} runs after {WARMUP_RUNS} warmup",
        data.total(),
        data.winget.len(),
        data.scoop.len(),
        data.msstore.len(),
    );
    println!(
        "catalog build enumerates via PackageProvider::search(\"\", usize::MAX) per provider; the trait has no enumerate method"
    );
    println!(
        "{:<20} {:>9} {:>8}  item counts",
        "case", "median ms", "max ms"
    );
    for row in &rows {
        println!(
            "{:<20} {:>9.3} {:>8.3}  {}",
            row.case, row.median_ms, row.max_ms, row.items
        );
    }
    println!(
        "ceilings (median): cold merged search <= {COLD_SEARCH_CEILING_MS:.0} ms, catalog build <= {CATALOG_BUILD_CEILING_MS:.0} ms"
    );

    let violations = ceiling_violations(cold.median_ms, build.median_ms);
    if violations.is_empty() {
        Ok(())
    } else {
        Err(format!(
            "benchmark ceiling exceeded: {}",
            violations.join("; ")
        ))
    }
}

/// Cached-search benchmark: the path a repeated query takes from disk.
///
/// The fixture catalog is written through the real [`CatalogStore`], loaded back
/// and read with `cached_search`, which is exactly what the app does when it
/// answers a repeated query from the local cache.
pub fn run_cache() -> Result<(), String> {
    let data = FixtureData::generate()?;
    let registry = fixture_registry(&data)?;
    let catalog = build_catalog(&providers(&data), &registry)?;
    let directory = std::env::temp_dir().join(format!("arca-bench-cache-{}", std::process::id()));
    let store = CatalogStore::at(directory.join("catalog.json"));

    let save = measure(|| -> Result<(), String> {
        let mut cache = CatalogCache::default();
        cache.record_search(SEARCH_QUERY, 1, &catalog.apps);
        store.save(&cache).map_err(|error| error.to_string())
    })?;

    let load = measure(|| {
        store
            .load()
            .map(|cache| cache.search_count())
            .map_err(|error| error.to_string())
    })?;

    let lookup = measure(|| -> Result<usize, String> {
        let cache = store.load().map_err(|error| error.to_string())?;
        cache
            .cached_search(SEARCH_QUERY)
            .map(|cached| cached.apps.len())
            .ok_or_else(|| String::from("the cached search disappeared"))
    })?;

    let bytes = std::fs::metadata(store.path())
        .map(|metadata| metadata.len())
        .unwrap_or_default();
    let _ = std::fs::remove_dir_all(&directory);

    let rows = [
        Row {
            case: "cache save",
            median_ms: save.median_ms,
            max_ms: save.max_ms,
            items: format!("{} apps -> {bytes} bytes", catalog.apps.len()),
        },
        Row {
            case: "cache load",
            median_ms: load.median_ms,
            max_ms: load.max_ms,
            items: format!("{} stored search(es)", load.last),
        },
        Row {
            case: "cached lookup",
            median_ms: lookup.median_ms,
            max_ms: lookup.max_ms,
            items: format!("{} apps returned", lookup.last),
        },
    ];

    println!(
        "cache benchmark: {} apps written, loaded and read back from a temporary CatalogStore; median of {TIMED_RUNS} runs after {WARMUP_RUNS} warmup",
        catalog.apps.len()
    );
    println!(
        "{:<20} {:>9} {:>8}  item counts",
        "case", "median ms", "max ms"
    );
    for row in &rows {
        println!(
            "{:<20} {:>9.3} {:>8.3}  {}",
            row.case, row.median_ms, row.max_ms, row.items
        );
    }

    let violations = cache_ceiling_violations(save.median_ms, load.median_ms, lookup.median_ms);
    if violations.is_empty() {
        Ok(())
    } else {
        Err(format!(
            "benchmark ceiling exceeded: {}",
            violations.join("; ")
        ))
    }
}

fn cache_ceiling_violations(save: f64, load: f64, lookup: f64) -> Vec<String> {
    let mut violations = Vec::new();
    if save > CACHE_SAVE_CEILING_MS {
        violations.push(format!(
            "cache save {save:.3} ms > {CACHE_SAVE_CEILING_MS:.0} ms"
        ));
    }
    if load > CACHE_LOAD_CEILING_MS {
        violations.push(format!(
            "cache load {load:.3} ms > {CACHE_LOAD_CEILING_MS:.0} ms"
        ));
    }
    if lookup > CACHE_LOOKUP_CEILING_MS {
        violations.push(format!(
            "cached lookup {lookup:.3} ms > {CACHE_LOOKUP_CEILING_MS:.0} ms"
        ));
    }
    violations
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn fixture_has_5000_packages_across_three_providers_deterministically() {
        let first = FixtureData::generate().expect("fixture generates");
        let second = FixtureData::generate().expect("fixture generates");
        assert_eq!(first.total(), PACKAGE_COUNT);
        assert_eq!(first.winget.len(), WINGET_PACKAGES);
        assert_eq!(first.scoop.len(), SCOOP_PACKAGES);
        assert_eq!(first.msstore.len(), MSSTORE_PACKAGES);
        assert_eq!(first.winget[0].package, second.winget[0].package);
        assert_eq!(
            first.winget[0].installer_sha256,
            second.winget[0].installer_sha256
        );
        assert_eq!(first.scoop[0].package, second.scoop[0].package);
        assert_eq!(first.msstore[0].package, second.msstore[0].package);
        assert!(first.winget.iter().any(|entry| entry.name.contains("Git")));
        assert!(
            first
                .scoop
                .iter()
                .all(|entry| entry.package.provider == ProviderKind::Scoop)
        );
        assert!(first.msstore.iter().all(|entry| entry.version.is_none()));
    }

    #[test]
    fn merged_search_merges_shared_packages_and_builds_the_full_catalog() {
        let data = FixtureData::generate().expect("fixture generates");
        let registry = fixture_registry(&data).expect("fixture registry builds");
        let providers = providers(&data);

        let search = merged_search(&providers, &registry, SEARCH_QUERY).expect("search succeeds");
        assert!(search.provider_hits > 0);
        assert!(search.provider_hits <= SEARCH_LIMIT * 3);
        assert!(search.apps.len() < search.provider_hits);

        let build = build_catalog(&providers, &registry).expect("catalog build succeeds");
        assert_eq!(build.package_count, PACKAGE_COUNT);
        assert_eq!(build.apps.len(), PACKAGE_COUNT - SHARED_MAPPINGS * 2);
        assert!(build.apps.iter().any(|app| app.refs().len() == 3));
    }

    #[test]
    fn median_uses_middle_sample_for_odd_and_even_counts() {
        let mut odd = [3.0, 1.0, 2.0, 5.0, 4.0];
        assert_eq!(median(&mut odd).expect("odd median"), 3.0);
        let mut even = [4.0, 1.0, 3.0, 2.0];
        assert_eq!(median(&mut even).expect("even median"), 2.5);
    }

    #[test]
    fn cache_ceiling_violations_name_only_exceeded_cases() {
        assert!(
            cache_ceiling_violations(
                CACHE_SAVE_CEILING_MS,
                CACHE_LOAD_CEILING_MS,
                CACHE_LOOKUP_CEILING_MS
            )
            .is_empty()
        );
        let violations = cache_ceiling_violations(
            CACHE_SAVE_CEILING_MS + 1.0,
            CACHE_LOAD_CEILING_MS + 1.0,
            CACHE_LOOKUP_CEILING_MS + 1.0,
        );
        assert_eq!(violations.len(), 3);
    }

    #[test]
    fn ceiling_violations_name_only_exceeded_cases() {
        assert!(ceiling_violations(COLD_SEARCH_CEILING_MS, CATALOG_BUILD_CEILING_MS).is_empty());
        let violations =
            ceiling_violations(COLD_SEARCH_CEILING_MS + 1.0, CATALOG_BUILD_CEILING_MS + 1.0);
        assert_eq!(violations.len(), 2);
    }
}
