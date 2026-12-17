//! WinGet community source adapter over the `winget` CLI.
//!
//! Only documented, non-interactive invocations are used. Output is treated as
//! untrusted text: arguments are passed as an argument vector, and parsing is
//! strict enough to fail loudly instead of inventing data.

use std::time::Duration;

use arca_core::{
    AvailableUpdate, CatalogApp, CatalogDetails, InstallScope, InstalledInstance, OperationKind,
    Ownership, PackageId, PackageProvider, PackageRef, ProviderCapabilities, ProviderError,
    ProviderHealth, ProviderKind, ProviderResult, SourceId,
};

use crate::declared_capabilities;
use crate::runner::{CommandOutput, CommandRequest, CommandRunner};
use crate::table;

/// Exit code WinGet returns when a query matches nothing (`0x8A15_0014`).
const NO_MATCH_CODE: i32 = 0x8A15_0014u32 as i32;

/// WinGet prints these messages when a command has no matching result.
const NO_PACKAGE_MARKER: &str = "No package found matching input criteria.";
const NO_INSTALLED_PACKAGE_PREFIX: &str = "No installed package found";
const NO_UPDATES_MARKER: &str = "No applicable update found";

/// WinGet shortens cells that do not fit the console width with this marker.
const TRUNCATION_MARKER: char = '…';

const PROBE_TIMEOUT: Duration = Duration::from_secs(10);

/// The window a probe attempt gets: the second attempt is the one that covers a cold start.
fn probe_timeout(attempt: usize) -> Duration {
    if attempt == 0 {
        PROBE_TIMEOUT
    } else {
        PROBE_TIMEOUT * 3
    }
}
const QUERY_TIMEOUT: Duration = Duration::from_secs(30);
const INVENTORY_TIMEOUT: Duration = Duration::from_secs(60);
const INSTALL_TIMEOUT: Duration = Duration::from_secs(15 * 60);
const UNINSTALL_TIMEOUT: Duration = Duration::from_secs(5 * 60);

/// Upper bound for a version string passed back to the CLI.
const MAX_VERSION_LEN: usize = 128;

/// A source reported by `winget source list`.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct WingetSource {
    pub name: String,
    pub argument: String,
    pub explicit: bool,
}

/// Read-only WinGet adapter.
#[derive(Clone, Debug)]
pub struct WingetProvider<R> {
    runner: R,
    source: SourceId,
    kind: ProviderKind,
    capabilities: ProviderCapabilities,
    program: String,
}

impl<R: CommandRunner> WingetProvider<R> {
    /// Uses the `winget` community source shipped with App Installer.
    pub fn new(runner: R) -> Self {
        Self {
            runner,
            source: community_source(),
            kind: ProviderKind::Winget,
            capabilities: declared_capabilities(ProviderKind::Winget),
            program: "winget".to_owned(),
        }
    }

    /// Targets another WinGet community source name.
    pub fn with_source(runner: R, source: SourceId) -> Self {
        Self {
            runner,
            source,
            kind: ProviderKind::Winget,
            capabilities: declared_capabilities(ProviderKind::Winget),
            program: "winget".to_owned(),
        }
    }

    /// Microsoft Store source through the same WinGet transport.
    ///
    /// Installing is offered: the store interface documents it and the transport
    /// below is the one exercised on the host. Inventory, update checking and
    /// removal stay disabled because `winget list --source msstore` reports
    /// nothing on the verified host, so a Store installation can neither be
    /// observed nor resolved to an exact offering for those operations.
    pub fn msstore(runner: R) -> Self {
        Self {
            runner,
            source: msstore_source(),
            kind: ProviderKind::MsStore,
            capabilities: declared_capabilities(ProviderKind::MsStore),
            program: "winget".to_owned(),
        }
    }

    pub fn source(&self) -> &SourceId {
        &self.source
    }

    /// Reports installed sources and their arguments.
    pub fn sources(&self) -> ProviderResult<Vec<WingetSource>> {
        let request = self.request(
            &["source", "list"],
            &["--disable-interactivity", "--output-locale", "en-US"],
            PROBE_TIMEOUT,
        );
        let output = self.run(&request)?;
        require_success(&output)?;
        let rows = parse_table(&output.stdout, &["Name", "Argument", "Explicit"])?;
        rows.into_iter()
            .map(|row| {
                let explicit = match row.get(2).copied().unwrap_or_default() {
                    "true" => true,
                    "false" => false,
                    other => {
                        return Err(ProviderError::InvalidOutput {
                            reason: format!("unknown explicit flag: {other}"),
                        });
                    }
                };
                Ok(WingetSource {
                    name: required_cell(&row, 0)?,
                    argument: required_cell(&row, 1)?,
                    explicit,
                })
            })
            .collect()
    }

    fn request(
        &self,
        command: &[&'static str],
        options: &[&'static str],
        timeout: Duration,
    ) -> CommandRequest {
        CommandRequest::new(&self.program)
            .args(command.iter().copied())
            .args(options.iter().copied())
            .with_timeout(timeout)
    }

    fn run(&self, request: &CommandRequest) -> ProviderResult<CommandOutput> {
        self.runner.run(request)
    }

    fn source_request(&self, subcommand: &'static str, timeout: Duration) -> CommandRequest {
        CommandRequest::new(&self.program)
            .args([subcommand, "--source", self.source.as_str()])
            .args(["--disable-interactivity", "--output-locale", "en-US"])
            .with_timeout(timeout)
    }

    fn mutate(
        &self,
        subcommand: &str,
        package: &PackageRef,
        version: Option<&str>,
        scope: InstallScope,
        timeout: Duration,
    ) -> ProviderResult<()> {
        // The read path refuses a ref from another source; a mutation must too,
        // or a mapping declaring provider Winget with the Store source would run
        // a Store install through this adapter's community capabilities.
        if package.provider != self.kind {
            return Err(ProviderError::Unsupported {
                operation: "an operation on a package from another provider",
            });
        }
        if package.source != self.source {
            return Err(ProviderError::Unsupported {
                operation: "an operation on a package from another source",
            });
        }
        let version = validate_version(version)?;
        let args = mutation_arguments(subcommand, package, version.as_deref(), scope);

        let output = self.run(
            &CommandRequest::new(&self.program)
                .args(args)
                .with_timeout(timeout),
        )?;
        if output.code == Some(0) {
            return Ok(());
        }
        if output.code == Some(NO_MATCH_CODE)
            || outputs_contain(&output, NO_PACKAGE_MARKER)
            || outputs_contain(&output, NO_INSTALLED_PACKAGE_PREFIX)
        {
            return Err(ProviderError::NotFound);
        }
        Err(mutation_failure(self.kind, subcommand, &output))
    }
}

/// The exact argument vector Arca passes for a mutation.
///
/// The user interface renders this preview from the same builder the provider
/// executes, so the confirmation cannot drift from the real command.
pub fn exact_arguments(
    kind: OperationKind,
    package: &PackageRef,
    version: Option<&str>,
    scope: InstallScope,
) -> ProviderResult<Vec<String>> {
    let subcommand = match kind {
        OperationKind::Install => "install",
        OperationKind::Update => "upgrade",
        OperationKind::Uninstall => "uninstall",
    };
    let version = validate_version(version)?;
    if version.is_some() && package.provider == ProviderKind::MsStore {
        // The Store delivers the version it decides on; a pin would be refused
        // or ignored, so the request is refused here instead of pretended.
        return Err(ProviderError::Unsupported {
            operation: "version-pinned Microsoft Store operations",
        });
    }
    // The Store decides where its package lands; a scope would be accepted and
    // then ignored, so a scoped Store request is refused instead of pretended.
    if scope != InstallScope::Unknown && package.provider == ProviderKind::MsStore {
        return Err(ProviderError::Unsupported {
            operation: "scoped Microsoft Store operations",
        });
    }
    Ok(mutation_arguments(
        subcommand,
        package,
        version.as_deref(),
        scope,
    ))
}

fn mutation_arguments(
    subcommand: &str,
    package: &PackageRef,
    version: Option<&str>,
    scope: InstallScope,
) -> Vec<String> {
    let mut args = vec![
        subcommand.to_owned(),
        "--source".to_owned(),
        package.source.as_str().to_owned(),
        "--id".to_owned(),
        package.id.as_str().to_owned(),
        "--exact".to_owned(),
        "--disable-interactivity".to_owned(),
        // Failure classification matches English markers, and ADR 0006 pins the
        // output locale so a localized host cannot turn NotFound into a generic
        // failure.
        "--output-locale".to_owned(),
        "en-US".to_owned(),
    ];
    if subcommand != "uninstall" {
        args.push("--accept-package-agreements".to_owned());
        args.push("--accept-source-agreements".to_owned());
    }
    if let Some(version) = version {
        args.push("--version".to_owned());
        args.push(version.to_owned());
    }
    // The scope observed for an installed package is what the manager must act
    // on: without it a machine install can be shadowed by a user-scope copy.
    if let Some(scope) = scope_argument(scope) {
        args.push("--scope".to_owned());
        args.push(scope.to_owned());
    }
    args
}

/// Winget's own spelling of a scope, or nothing when the scope is unknown.
fn scope_argument(scope: InstallScope) -> Option<&'static str> {
    match scope {
        InstallScope::User => Some("user"),
        InstallScope::Machine => Some("machine"),
        InstallScope::Unknown => None,
    }
}

/// Versions are untrusted display data: reject empty or control characters
/// before they become an argument.
fn validate_version(version: Option<&str>) -> ProviderResult<Option<String>> {
    let Some(version) = version else {
        return Ok(None);
    };
    let version = version.trim();
    if version.is_empty() {
        return Err(ProviderError::InvalidOutput {
            reason: "version must not be empty".to_owned(),
        });
    }
    if version.len() > MAX_VERSION_LEN {
        return Err(ProviderError::InvalidOutput {
            reason: format!("version is longer than {MAX_VERSION_LEN} bytes"),
        });
    }
    if version.chars().any(|c| c.is_control() || c.is_whitespace()) {
        return Err(ProviderError::InvalidOutput {
            reason: "version contains whitespace or control characters".to_owned(),
        });
    }
    Ok(Some(version.to_owned()))
}

impl<R: CommandRunner> WingetProvider<R> {
    /// Reads the rows of a search answer, skipping rows the console cut short.
    fn apps_from_output(
        &self,
        output: &CommandOutput,
        limit: usize,
    ) -> ProviderResult<Vec<CatalogApp>> {
        let rows = parse_table(&output.stdout, &["Name", "Id", "Version"])?;
        let mut apps = Vec::new();
        for row in rows {
            if apps.len() >= limit {
                break;
            }
            // A narrow console can cut a row before its id; that row cannot
            // identify a package, while later rows remain usable.
            if is_truncated_row(&row) {
                continue;
            }
            apps.push(self.app_from_row(&row)?);
        }
        Ok(apps)
    }

    /// Searches the tags the source publishes.
    ///
    /// WinGet matches the manifest's own tag list, so the answer is the
    /// source's classification rather than a name or description match. Only
    /// WinGet publishes tags among the configured sources.
    pub fn search_tag(&self, tag: &str, limit: usize) -> ProviderResult<Vec<CatalogApp>> {
        let tag = tag.trim();
        if tag.is_empty() {
            return Err(ProviderError::InvalidOutput {
                reason: "search tag must not be empty".to_owned(),
            });
        }
        if limit == 0 {
            return Ok(Vec::new());
        }

        let request = self
            .source_request("search", QUERY_TIMEOUT)
            .arg("--tag")
            .arg(tag);
        let output = self.run(&request)?;
        if is_no_match(&output) {
            return Ok(Vec::new());
        }
        require_success(&output)?;
        self.apps_from_output(&output, limit)
    }
}

impl<R: CommandRunner> PackageProvider for WingetProvider<R> {
    fn kind(&self) -> ProviderKind {
        self.kind
    }

    fn capabilities(&self) -> ProviderCapabilities {
        self.capabilities
    }

    fn health(&self) -> ProviderResult<ProviderHealth> {
        // A cold start on a busy machine can outlast the first window, and a
        // killed probe says nothing about the source: ask once more with more
        // room before calling it broken.
        for attempt in 0..2 {
            let timeout = probe_timeout(attempt);
            let request = self.request(&["--version"], &[], timeout);
            let output = match self.run(&request) {
                Ok(output) => output,
                Err(ProviderError::Unavailable { .. }) => return Ok(missing_guidance()),
                Err(error) => return Err(error),
            };
            if output.code == Some(0) {
                return Ok(match parse_version(&output.stdout) {
                    Some(version) => ProviderHealth::Ready {
                        version: Some(version),
                    },
                    None => ProviderHealth::Broken {
                        reason: "winget did not report a version".to_owned(),
                    },
                });
            }
            if output.code.is_some() || attempt == 1 {
                return Ok(ProviderHealth::Broken {
                    reason: match output.code {
                        Some(_) => first_reported_line(&output),
                        None => format!("winget did not answer within {} s", timeout.as_secs()),
                    },
                });
            }
        }
        Ok(ProviderHealth::Broken {
            reason: "winget did not answer".to_owned(),
        })
    }

    fn search(&self, query: &str, limit: usize) -> ProviderResult<Vec<CatalogApp>> {
        if query.trim().is_empty() {
            return Err(ProviderError::InvalidOutput {
                reason: "search query must not be empty".to_owned(),
            });
        }
        if limit == 0 {
            return Ok(Vec::new());
        }

        let request = self
            .source_request("search", QUERY_TIMEOUT)
            .arg("--query")
            .arg(query);
        let output = self.run(&request)?;
        if is_no_match(&output) {
            return Ok(Vec::new());
        }
        require_success(&output)?;
        self.apps_from_output(&output, limit)
    }

    fn details(&self, package: &PackageRef) -> ProviderResult<CatalogDetails> {
        if package.provider != self.kind {
            return Err(ProviderError::Unsupported {
                operation: "details for a package from another provider",
            });
        }
        // The request always targets this adapter's configured source, so a ref
        // from another source would silently describe a different package.
        if package.source != self.source {
            return Err(ProviderError::Unsupported {
                operation: "details for a package from another source",
            });
        }
        let request = self
            .source_request("show", QUERY_TIMEOUT)
            .arg("--id")
            .arg(package.id.as_str())
            .arg("--exact");
        let output = self.run(&request)?;
        if is_no_match(&output) {
            return Err(ProviderError::NotFound);
        }
        require_success(&output)?;
        parse_details(&output.stdout, package)
    }

    fn installed(&self) -> ProviderResult<Vec<InstalledInstance>> {
        if !self.capabilities.list_installed {
            return Err(ProviderError::Unsupported {
                operation: "inventory for the Microsoft Store source",
            });
        }
        let request = self.request(
            &["list"],
            &["--disable-interactivity", "--output-locale", "en-US"],
            INVENTORY_TIMEOUT,
        );
        let output = self.run(&request)?;
        if is_empty_inventory(&output) {
            return Ok(Vec::new());
        }
        require_success(&output)?;

        let rows = parse_table(
            &output.stdout,
            &["Name", "Id", "Version", "Available", "Source"],
        )?;
        let mut instances = Vec::new();
        for row in rows {
            // Rows without a source are ARP entries whose owner is unknown;
            // this adapter only claims installations it can attribute.
            if row.get(4).copied().unwrap_or_default() != self.source.as_str() {
                continue;
            }
            let id_cell = row.get(1).copied().unwrap_or_default().trim();
            let version_cell = row.get(2).copied().unwrap_or_default().trim();
            if id_cell.is_empty()
                || version_cell.is_empty()
                || is_truncated_cell(id_cell)
                || is_truncated_cell(version_cell)
            {
                continue;
            }
            let id = PackageId::new(id_cell).map_err(|error| ProviderError::InvalidOutput {
                reason: format!("invalid package id: {error}"),
            })?;
            let name_cell = row.first().copied().unwrap_or_default().trim();
            instances.push(InstalledInstance {
                display_name: (!name_cell.is_empty() && !is_truncated_cell(name_cell))
                    .then(|| name_cell.to_owned()),
                package: PackageRef::new(ProviderKind::Winget, self.source.clone(), id),
                installed_version: version_cell.to_owned(),
                scope: InstallScope::Unknown,
                ownership: Ownership::Observed {
                    provider: ProviderKind::Winget,
                },
            });
        }
        Ok(instances)
    }

    fn updates(&self) -> ProviderResult<Vec<AvailableUpdate>> {
        if !self.capabilities.check_updates {
            return Err(ProviderError::Unsupported {
                operation: "update checking for the Microsoft Store source",
            });
        }
        let request = self.request(
            &["upgrade"],
            &["--disable-interactivity", "--output-locale", "en-US"],
            QUERY_TIMEOUT,
        );
        let output = self.run(&request)?;
        if has_no_updates(&output) {
            return Ok(Vec::new());
        }
        require_success(&output)?;

        let rows = parse_table(
            &output.stdout,
            &["Name", "Id", "Version", "Available", "Source"],
        )?;
        let mut updates = Vec::new();
        for row in rows {
            // Footer lines ("51 upgrades available.") leave Source empty and
            // are skipped here; only rows attributed to this source are updates.
            if row.get(4).copied().unwrap_or_default() != self.source.as_str() {
                continue;
            }
            let id_cell = row.get(1).copied().unwrap_or_default().trim();
            let installed_cell = row.get(2).copied().unwrap_or_default().trim();
            let available_cell = row.get(3).copied().unwrap_or_default().trim();
            if [id_cell, installed_cell, available_cell]
                .iter()
                .any(|cell| cell.is_empty() || is_truncated_cell(cell))
            {
                continue;
            }
            let id = PackageId::new(id_cell).map_err(|error| ProviderError::InvalidOutput {
                reason: format!("invalid package id: {error}"),
            })?;
            if available_cell == installed_cell {
                continue;
            }
            let name_cell = row.first().copied().unwrap_or_default().trim();
            updates.push(AvailableUpdate {
                instance: InstalledInstance {
                    display_name: (!name_cell.is_empty() && !is_truncated_cell(name_cell))
                        .then(|| name_cell.to_owned()),
                    package: PackageRef::new(self.kind, self.source.clone(), id),
                    installed_version: installed_cell.to_owned(),
                    scope: InstallScope::Unknown,
                    ownership: Ownership::Observed {
                        provider: self.kind,
                    },
                },
                available_version: available_cell.to_owned(),
            });
        }
        Ok(updates)
    }

    fn install(
        &self,
        package: &PackageRef,
        version: Option<&str>,
        scope: InstallScope,
    ) -> ProviderResult<()> {
        self.require_mutation("install")?;
        self.mutate("install", package, version, scope, INSTALL_TIMEOUT)
    }

    fn update(
        &self,
        package: &PackageRef,
        version: Option<&str>,
        scope: InstallScope,
    ) -> ProviderResult<()> {
        self.require_mutation("update")?;
        self.mutate("upgrade", package, version, scope, INSTALL_TIMEOUT)
    }

    fn uninstall(&self, package: &PackageRef, scope: InstallScope) -> ProviderResult<()> {
        self.require_mutation("uninstall")?;
        self.mutate("uninstall", package, None, scope, UNINSTALL_TIMEOUT)
    }
}

impl<R: CommandRunner> WingetProvider<R> {
    fn app_from_row(&self, row: &[&str]) -> ProviderResult<CatalogApp> {
        let name = required_cell(row, 0)?;
        let id = required_cell(row, 1)?;
        let version = row.get(2).copied().unwrap_or_default().trim();
        let package = PackageRef::new(
            self.kind,
            self.source.clone(),
            PackageId::new(id).map_err(|error| ProviderError::InvalidOutput {
                reason: format!("invalid package id: {error}"),
            })?,
        );
        let mut app =
            CatalogApp::new(name, vec![package]).map_err(|error| ProviderError::InvalidOutput {
                reason: format!("invalid catalog app: {error}"),
            })?;
        if !version.is_empty() && version != "Unknown" && !is_truncated_cell(version) {
            app = app.with_version(version);
        }
        Ok(app)
    }

    fn require_mutation(&self, operation: &'static str) -> ProviderResult<()> {
        let supported = match operation {
            "install" => self.capabilities.install,
            "update" => self.capabilities.update,
            _ => self.capabilities.uninstall,
        };
        if supported {
            Ok(())
        } else {
            Err(ProviderError::Unsupported { operation })
        }
    }
}

/// The community source name shipped with WinGet; the literal is valid by construction.
fn community_source() -> SourceId {
    SourceId::new("winget").expect("static source id is non-empty without whitespace")
}

fn msstore_source() -> SourceId {
    SourceId::new("msstore").expect("static source id is non-empty without whitespace")
}

fn missing_guidance() -> ProviderHealth {
    ProviderHealth::Missing {
        guidance: "App Installer (winget) was not found on PATH. Install or repair Microsoft \
                   App Installer from its official Store listing, then probe again."
            .to_owned(),
    }
}

fn parse_version(stdout: &str) -> Option<String> {
    stdout
        .lines()
        .map(str::trim)
        .find(|line| !line.is_empty())
        .map(|line| line.trim_start_matches(['v', 'V']).to_owned())
}

fn outputs_contain(output: &CommandOutput, marker: &str) -> bool {
    output.stdout.contains(marker) || output.stderr.contains(marker)
}

fn is_no_match(output: &CommandOutput) -> bool {
    output.code == Some(NO_MATCH_CODE) || outputs_contain(output, NO_PACKAGE_MARKER)
}

fn is_empty_inventory(output: &CommandOutput) -> bool {
    output.code == Some(NO_MATCH_CODE) || outputs_contain(output, NO_INSTALLED_PACKAGE_PREFIX)
}

fn has_no_updates(output: &CommandOutput) -> bool {
    output.code == Some(NO_MATCH_CODE)
        || outputs_contain(output, NO_INSTALLED_PACKAGE_PREFIX)
        || outputs_contain(output, NO_UPDATES_MARKER)
}

fn is_truncated_cell(cell: &str) -> bool {
    cell.trim_end().ends_with(TRUNCATION_MARKER)
}

fn is_truncated_row(row: &[&str]) -> bool {
    let name = row.first().copied().unwrap_or_default().trim();
    let id = row.get(1).copied().unwrap_or_default().trim();
    name.is_empty() || id.is_empty() || is_truncated_cell(id)
}

fn require_success(output: &CommandOutput) -> ProviderResult<()> {
    if output.code == Some(0) {
        return Ok(());
    }
    Err(ProviderError::Unavailable {
        reason: format!(
            "winget exited with {:?}: {}",
            output.code,
            first_reported_line(output)
        ),
    })
}

/// winget's own diagnostic when it refuses a user-scope change from an elevated
/// process. It is a property of the request, not of the installation.
const ELEVATED_CONTEXT_MARKER: &str = "administrator context";

/// A refused mutation is reported as a refusal, never as a broken manager.
///
/// The elevated-context case is the one every administrator-run copy of Arca
/// hits: winget exits non-zero and nothing else in the UI explains it, so the
/// reason carries the remedy the user has to apply.
fn mutation_failure(
    provider: ProviderKind,
    subcommand: &str,
    output: &CommandOutput,
) -> ProviderError {
    let command = if subcommand.is_empty() {
        "winget".to_owned()
    } else {
        format!("winget {subcommand}")
    };
    let reason = format!(
        "{command} exited with {:?}: {}",
        output.code,
        first_reported_line(output)
    );
    if outputs_contain(output, ELEVATED_CONTEXT_MARKER) {
        return ProviderError::PermissionDenied {
            reason: format!(
                "{reason} (winget refuses user-scope changes from an elevated process; restart Arca without administrator rights)"
            ),
        };
    }
    if provider == ProviderKind::MsStore {
        // WinGet surfaces Store failures as an HRESULT without naming the cause;
        // the Store itself decides availability by account, region and terms.
        return ProviderError::OperationFailed {
            reason: format!(
                "{reason} (the Microsoft Store decides availability by account, region and terms; check those in the Store app, then try again)"
            ),
        };
    }
    ProviderError::OperationFailed { reason }
}

fn first_reported_line(output: &CommandOutput) -> String {
    output
        .stderr
        .lines()
        .chain(output.stdout.lines())
        .map(str::trim)
        .find(|line| !line.is_empty())
        .unwrap_or("no diagnostic output")
        .to_owned()
}

fn required_cell(row: &[&str], index: usize) -> ProviderResult<String> {
    match row.get(index).map(|cell| cell.trim()) {
        Some(cell) if !cell.is_empty() => Ok(cell.to_owned()),
        _ => Err(ProviderError::InvalidOutput {
            reason: format!("table row is missing column {index}"),
        }),
    }
}

fn parse_details(text: &str, package: &PackageRef) -> ProviderResult<CatalogDetails> {
    let mut lines = text.lines().map(|line| line.trim_end_matches('\r'));
    let header = lines
        .by_ref()
        .map(str::trim)
        .find(|line| !line.is_empty())
        .ok_or_else(|| ProviderError::InvalidOutput {
            reason: "empty details output".to_owned(),
        })?;
    let (name, found_id) = parse_found_line(header)?;
    if found_id != package.id.as_str() {
        return Err(ProviderError::InvalidOutput {
            reason: format!(
                "details describe {found_id}, not the requested {}",
                package.id
            ),
        });
    }

    let mut fields: Vec<(String, String)> = Vec::new();
    for line in lines {
        if line.trim().is_empty() {
            continue;
        }
        if let Some(continuation) = line.strip_prefix("  ") {
            let (_, value) = fields
                .last_mut()
                .ok_or_else(|| ProviderError::InvalidOutput {
                    reason: format!("continuation without a field: {line}"),
                })?;
            if !value.is_empty() {
                value.push('\n');
            }
            value.push_str(continuation.trim_end());
            continue;
        }
        let (key, value) = line
            .split_once(':')
            .ok_or_else(|| ProviderError::InvalidOutput {
                reason: format!("unexpected details line: {line}"),
            })?;
        fields.push((key.trim().to_owned(), value.trim().to_owned()));
    }

    // WinGet prints `Unknown` when the source cannot report a version; that is
    // absence of evidence, not a version string.
    let version = field(&fields, "Version")
        .map(str::to_owned)
        .filter(|version| version != "Unknown");
    // Nested installer lines are continuations of `Installer:`, so read the
    // Store product id from its own line instead of the top-level fields.
    let store_product_id = text.lines().find_map(|line| {
        line.trim()
            .strip_prefix("Store Product Id:")
            .map(|value| value.trim().to_owned())
            .filter(|value| !value.is_empty())
    });
    let installer_sha256 = text.lines().find_map(|line| {
        line.trim()
            .strip_prefix("Installer SHA256:")
            .map(|value| value.trim().to_owned())
            .filter(|value| !value.is_empty())
    });
    // `Agreements:` lines are nested continuations in the same way; read the
    // Store's pricing, category and terms directly from their own lines.
    let agreement_line = |key: &str| {
        text.lines().find_map(|line| {
            line.trim()
                .strip_prefix(key)
                .map(|value| value.trim().to_owned())
                .filter(|value| !value.is_empty())
        })
    };
    let pricing = agreement_line("Pricing:");
    let category = agreement_line("Category:");
    let terms_url = agreement_line("Terms of Transaction:");

    Ok(CatalogDetails {
        package: package.clone(),
        name,
        version,
        publisher: field(&fields, "Publisher").map(str::to_owned),
        description: field(&fields, "Description").map(str::to_owned),
        homepage: field(&fields, "Homepage").map(str::to_owned),
        license: field(&fields, "License").map(str::to_owned),
        installer_sha256,
        store_product_id,
        pricing,
        category,
        terms_url,
    })
}

fn parse_found_line(line: &str) -> ProviderResult<(String, String)> {
    let rest = line
        .strip_prefix("Found ")
        .ok_or_else(|| ProviderError::InvalidOutput {
            reason: format!("details do not start with a Found line: {line}"),
        })?;
    let (name, bracketed) = rest
        .rsplit_once(" [")
        .ok_or_else(|| ProviderError::InvalidOutput {
            reason: format!("details header has no bracketed id: {line}"),
        })?;
    let id = bracketed
        .strip_suffix(']')
        .ok_or_else(|| ProviderError::InvalidOutput {
            reason: format!("details header has no closing bracket: {line}"),
        })?;
    if name.trim().is_empty() || id.trim().is_empty() {
        return Err(ProviderError::InvalidOutput {
            reason: format!("details header is incomplete: {line}"),
        });
    }
    Ok((name.trim().to_owned(), id.trim().to_owned()))
}

fn field<'a>(fields: &'a [(String, String)], key: &str) -> Option<&'a str> {
    fields
        .iter()
        .find(|(name, _)| name == key)
        .map(|(_, value)| value.as_str())
}

/// Parses a fixed-width WinGet table by locating the header columns.
fn parse_table<'a>(text: &'a str, expected: &[&str]) -> ProviderResult<Vec<Vec<&'a str>>> {
    table::parse_table(text, expected).ok_or_else(|| ProviderError::InvalidOutput {
        reason: format!("no {expected:?} table header found"),
    })
}

#[cfg(test)]
mod tests {
    use std::cell::RefCell;

    use super::*;

    #[derive(Debug)]
    struct FakeRunner {
        result: ProviderResult<CommandOutput>,
    }

    impl FakeRunner {
        fn ok(text: &str, code: Option<i32>) -> Self {
            Self {
                result: Ok(CommandOutput {
                    code,
                    stdout: text.to_owned(),
                    stderr: String::new(),
                }),
            }
        }

        fn failing(error: ProviderError) -> Self {
            Self { result: Err(error) }
        }
    }

    impl CommandRunner for FakeRunner {
        fn run(&self, _request: &CommandRequest) -> ProviderResult<CommandOutput> {
            self.result.clone()
        }
    }

    #[derive(Debug)]
    struct RecordingRunner {
        calls: RefCell<Vec<CommandRequest>>,
        output: CommandOutput,
    }

    impl Default for RecordingRunner {
        fn default() -> Self {
            Self {
                calls: RefCell::new(Vec::new()),
                output: CommandOutput {
                    code: Some(0),
                    stdout: String::new(),
                    stderr: String::new(),
                },
            }
        }
    }

    impl RecordingRunner {
        fn with_output(output: CommandOutput) -> Self {
            Self {
                calls: RefCell::new(Vec::new()),
                output,
            }
        }
    }

    impl CommandRunner for RecordingRunner {
        fn run(&self, request: &CommandRequest) -> ProviderResult<CommandOutput> {
            self.calls.borrow_mut().push(request.clone());
            Ok(self.output.clone())
        }
    }

    fn contains_pair(args: &[String], key: &str, value: &str) -> bool {
        args.windows(2)
            .any(|pair| pair[0] == key && pair[1] == value)
    }

    #[derive(Debug)]
    struct ExplodingRunner;

    impl CommandRunner for ExplodingRunner {
        fn run(&self, _request: &CommandRequest) -> ProviderResult<CommandOutput> {
            panic!("the zero-limit search must not execute winget");
        }
    }

    fn provider_fn(runner: FakeRunner) -> WingetProvider<FakeRunner> {
        WingetProvider::new(runner)
    }

    fn provider(runner: FakeRunner) -> WingetProvider<FakeRunner> {
        provider_fn(runner)
    }

    fn fixture(name: &str) -> &'static str {
        match name {
            "version" => include_str!("../tests/fixtures/winget/version.txt"),
            "source-list" => include_str!("../tests/fixtures/winget/source-list.txt"),
            "search-git-exact" => include_str!("../tests/fixtures/winget/search-git-exact.txt"),
            "search-none" => include_str!("../tests/fixtures/winget/search-none.txt"),
            "search-tag-compression" => {
                include_str!("../tests/fixtures/winget/search-tag-compression.txt")
            }
            "show-git" => include_str!("../tests/fixtures/winget/show-git.txt"),
            "upgrade-list" => include_str!("../tests/fixtures/winget/upgrade-list.txt"),
            "list-git" => include_str!("../tests/fixtures/winget/list-git.txt"),
            "list-git-exact" => include_str!("../tests/fixtures/winget/list-git-exact.txt"),
            "msstore-search-whatsapp" => {
                include_str!("../tests/fixtures/winget/msstore-search-whatsapp.txt")
            }
            "msstore-show-whatsapp" => {
                include_str!("../tests/fixtures/winget/msstore-show-whatsapp.txt")
            }
            other => panic!("unknown fixture {other}"),
        }
    }

    fn msstore_ref(id: &str) -> PackageRef {
        PackageRef::new(
            ProviderKind::MsStore,
            SourceId::new("msstore").unwrap(),
            PackageId::new(id).unwrap(),
        )
    }

    #[test]
    fn msstore_search_omits_the_unknown_version_marker() {
        let provider =
            WingetProvider::msstore(FakeRunner::ok(fixture("msstore-search-whatsapp"), Some(0)));
        let apps = provider.search("whatsapp", 10).unwrap();
        assert_eq!(apps.len(), 1);
        assert_eq!(apps[0].display_name(), "WhatsApp");
        assert_eq!(apps[0].version(), None);
        let package = &apps[0].refs()[0];
        assert_eq!(package.provider, ProviderKind::MsStore);
        assert_eq!(package.source.as_str(), "msstore");
        assert_eq!(package.id.as_str(), "9NKSQGP7F2NH");
    }

    #[test]
    fn msstore_details_keep_unknown_version_absent() {
        let provider =
            WingetProvider::msstore(FakeRunner::ok(fixture("msstore-show-whatsapp"), Some(0)));
        let details = provider.details(&msstore_ref("9NKSQGP7F2NH")).unwrap();
        assert_eq!(details.name, "WhatsApp");
        assert_eq!(details.version, None);
        assert_eq!(details.publisher.as_deref(), Some("WhatsApp Inc."));
        assert_eq!(details.installer_sha256, None);
        assert_eq!(details.store_product_id.as_deref(), Some("9NKSQGP7F2NH"));
        assert_eq!(details.pricing.as_deref(), Some("Free"));
        assert_eq!(details.category.as_deref(), Some("Social"));
        assert_eq!(
            details.terms_url.as_deref(),
            Some("https://aka.ms/microsoft-store-terms-of-transaction")
        );
    }

    #[test]
    fn a_store_mutation_failure_keeps_the_store_rules_with_the_reason() {
        let provider = WingetProvider::msstore(RecordingRunner::with_output(CommandOutput {
            code: Some(1),
            stdout: String::new(),
            stderr: "MSStore install failed. ProductId: 9NKSQGP7F2NH HResult: 0x80070005"
                .to_owned(),
        }));
        let error = provider
            .install(&msstore_ref("9NKSQGP7F2NH"), None, InstallScope::Unknown)
            .unwrap_err();
        let message = error.to_string();
        assert!(message.contains("MSStore install failed"), "{message}");
        assert!(message.contains("account, region and terms"), "{message}");
    }

    #[test]
    fn msstore_offers_installing_and_refuses_the_rest() {
        let provider = WingetProvider::msstore(RecordingRunner::default());
        let capabilities = provider.capabilities();
        assert!(capabilities.search);
        assert!(capabilities.details);
        assert!(capabilities.install);
        assert!(!capabilities.list_installed);
        assert!(!capabilities.update);
        assert!(!capabilities.uninstall);

        let package = msstore_ref("9NKSQGP7F2NH");
        assert!(matches!(
            provider.installed(),
            Err(ProviderError::Unsupported { .. })
        ));
        assert!(matches!(
            provider.uninstall(&package, InstallScope::Unknown),
            Err(ProviderError::Unsupported { .. })
        ));
        assert_eq!(provider.runner.calls.borrow().len(), 0);
    }

    fn git_ref() -> PackageRef {
        PackageRef::new(
            ProviderKind::Winget,
            SourceId::new("winget").unwrap(),
            PackageId::new("Git.Git").unwrap(),
        )
    }

    #[test]
    fn a_probe_that_was_killed_is_asked_again_before_it_is_called_broken() {
        #[derive(Debug)]
        struct Twice {
            waits: std::rc::Rc<std::cell::RefCell<Vec<Duration>>>,
        }

        impl CommandRunner for Twice {
            fn run(&self, request: &CommandRequest) -> ProviderResult<CommandOutput> {
                let mut waits = self.waits.borrow_mut();
                waits.push(request.timeout);
                let attempt = waits.len();
                drop(waits);
                Ok(CommandOutput {
                    code: (attempt > 1).then_some(0),
                    stdout: if attempt > 1 {
                        fixture("version").to_owned()
                    } else {
                        String::new()
                    },
                    stderr: String::new(),
                })
            }
        }

        let waits = std::rc::Rc::new(std::cell::RefCell::new(Vec::new()));
        let provider = WingetProvider::new(Twice {
            waits: std::rc::Rc::clone(&waits),
        });
        assert_eq!(
            provider.health().unwrap(),
            ProviderHealth::Ready {
                version: Some("1.30.320".to_owned())
            }
        );
        let waits = waits.borrow();
        assert_eq!(waits.len(), 2, "a killed probe is retried once");
        assert!(waits[1] > waits[0], "the retry waits longer than the first");
    }

    #[test]
    fn a_probe_that_never_answers_names_the_wait_it_gave_up_on() {
        #[derive(Debug)]
        struct NeverAnswers;

        impl CommandRunner for NeverAnswers {
            fn run(&self, _request: &CommandRequest) -> ProviderResult<CommandOutput> {
                Ok(CommandOutput {
                    code: None,
                    stdout: String::new(),
                    stderr: String::new(),
                })
            }
        }

        let health = WingetProvider::new(NeverAnswers).health().unwrap();
        assert_eq!(
            health,
            ProviderHealth::Broken {
                reason: "winget did not answer within 30 s".to_owned()
            }
        );
    }

    #[test]
    fn health_reports_the_cli_version() {
        let provider = provider(FakeRunner::ok(fixture("version"), Some(0)));
        assert_eq!(
            provider.health().unwrap(),
            ProviderHealth::Ready {
                version: Some("1.30.320".to_owned())
            }
        );
    }

    #[test]
    fn missing_cli_is_a_health_state_not_an_error() {
        let provider = provider(FakeRunner::failing(ProviderError::Unavailable {
            reason: "winget was not found on PATH".to_owned(),
        }));
        assert!(matches!(
            provider.health().unwrap(),
            ProviderHealth::Missing { .. }
        ));
    }

    #[test]
    fn sources_are_parsed_with_explicit_flags() {
        let provider = provider(FakeRunner::ok(fixture("source-list"), Some(0)));
        let sources = provider.sources().unwrap();
        assert_eq!(sources.len(), 3);
        assert_eq!(sources[0].name, "msstore");
        assert!(!sources[0].explicit);
        assert_eq!(sources[2].name, "winget-font");
        assert!(sources[2].explicit);
    }

    #[test]
    fn exact_search_returns_a_source_qualified_candidate() {
        let provider = provider(FakeRunner::ok(fixture("search-git-exact"), Some(0)));
        let apps = provider.search("Git.Git", 10).unwrap();
        assert_eq!(apps.len(), 1);
        assert_eq!(apps[0].display_name(), "Git");
        assert_eq!(apps[0].version(), Some("2.56.1.2"));
        assert_eq!(apps[0].refs()[0].id.as_str(), "Git.Git");
        assert_eq!(apps[0].refs()[0].source.as_str(), "winget");
    }

    #[test]
    fn cjk_names_do_not_shift_the_id_column() {
        let text = "\
Name                  Id             Version\r
--------------------------------------------\r
微信读书              XP8C2F455C83C7 Unknown\r
";
        let provider = provider(FakeRunner::ok(text, Some(0)));
        let apps = provider.search("微信", 5).unwrap();
        assert_eq!(apps.len(), 1);
        assert_eq!(apps[0].display_name(), "微信读书");
        assert_eq!(apps[0].refs()[0].id.as_str(), "XP8C2F455C83C7");
    }

    #[test]
    fn extra_columns_do_not_bleed_into_the_last_requested_cell() {
        // Winget adds a Match column for tag matches; Version must stop there.
        let text = "\
Name                 Id                       Version   Match     Source\r
-------------------------------------------------------------------------\r
OpenCherry Desktop   4nry.OpenCherryDesktop   0.0.1     Tag: git  winget\r
";
        let provider = provider(FakeRunner::ok(text, Some(0)));
        let apps = provider.search("git", 5).unwrap();
        assert_eq!(apps.len(), 1);
        assert_eq!(apps[0].refs()[0].id.as_str(), "4nry.OpenCherryDesktop");
        assert_eq!(apps[0].version(), Some("0.0.1"));
    }

    #[test]
    fn updates_reads_the_real_upgrade_table_and_footer() {
        let provider = provider(FakeRunner::ok(fixture("upgrade-list"), Some(0)));
        let updates = provider.updates().expect("updates");
        assert_eq!(updates.len(), 2);
        assert_eq!(updates[0].instance.package.id.as_str(), "7zip.7zip");
        assert_eq!(updates[0].instance.installed_version, "26.03");
        assert_eq!(updates[0].available_version, "26.06");
        assert_eq!(updates[0].instance.package.provider, ProviderKind::Winget);
        assert_eq!(updates[1].instance.package.id.as_str(), "yetone.Alma");
    }

    #[test]
    fn updates_reports_none_when_winget_says_there_is_nothing_to_do() {
        let provider = provider(FakeRunner::ok(
            "No installed package found matching input criteria.",
            Some(0),
        ));
        assert!(provider.updates().expect("updates").is_empty());
        let empty = provider_fn(FakeRunner::ok("", Some(NO_MATCH_CODE)));
        assert!(empty.updates().expect("updates").is_empty());
    }

    #[test]
    fn msstore_does_not_claim_update_checking() {
        let runner = RecordingRunner::default();
        let provider = WingetProvider::msstore(runner);
        assert!(!provider.capabilities().check_updates);
        assert!(matches!(
            provider.updates(),
            Err(ProviderError::Unsupported { .. })
        ));
        assert!(provider.runner.calls.borrow().is_empty());
    }

    #[test]
    fn a_store_install_runs_through_the_store_source() {
        let provider = WingetProvider::msstore(RecordingRunner::with_output(CommandOutput {
            code: Some(0),
            stdout: "Found App Installer [9NBLGGH4NNS1]\nSuccessfully installed\n".to_owned(),
            stderr: String::new(),
        }));
        let store_ref = PackageRef::new(
            ProviderKind::MsStore,
            SourceId::new("msstore").expect("static source"),
            PackageId::new("9NBLGGH4NNS1").expect("static id"),
        );
        provider
            .install(&store_ref, None, InstallScope::Unknown)
            .expect("store install");

        let calls = provider.runner.calls.borrow();
        assert_eq!(calls.len(), 1);
        let args = &calls[0].args;
        assert_eq!(args.first().map(String::as_str), Some("install"));
        assert!(contains_pair(args, "--source", "msstore"));
        assert!(contains_pair(args, "--id", "9NBLGGH4NNS1"));
        assert!(args.iter().any(|arg| arg == "--accept-package-agreements"));
    }

    #[test]
    fn a_store_inventory_request_is_refused_rather_than_answered_empty() {
        let provider = WingetProvider::msstore(RecordingRunner::default());
        assert!(matches!(
            provider.installed(),
            Err(ProviderError::Unsupported { .. })
        ));
        assert!(provider.runner.calls.borrow().is_empty());
    }

    #[test]
    fn a_tag_search_keeps_the_match_column_out_of_the_version() {
        let provider = provider(FakeRunner::ok(fixture("search-tag-compression"), Some(0)));
        let apps = provider.search_tag("compression", 10).unwrap();
        assert_eq!(apps.len(), 6);
        let seven_zip = apps
            .iter()
            .find(|app| app.refs()[0].id.as_str() == "7zip.7zip")
            .expect("7-Zip in the tag table");
        assert_eq!(seven_zip.display_name(), "7-Zip");
        assert_eq!(seven_zip.version(), Some("26.06"));
        assert_eq!(seven_zip.refs()[0].source.as_str(), "winget");
    }

    #[test]
    fn a_tag_search_asks_the_source_for_that_tag() {
        let provider = WingetProvider::new(RecordingRunner::with_output(CommandOutput {
            code: Some(0),
            stdout: fixture("search-tag-compression").to_owned(),
            stderr: String::new(),
        }));
        provider.search_tag("compression", 10).unwrap();

        let calls = provider.runner.calls.borrow();
        assert_eq!(calls.len(), 1);
        let args = &calls[0].args;
        assert_eq!(args.first().map(String::as_str), Some("search"));
        assert!(contains_pair(args, "--tag", "compression"));
        assert!(contains_pair(args, "--source", "winget"));
    }

    #[test]
    fn an_empty_tag_is_refused_before_any_process_runs() {
        let provider = WingetProvider::new(RecordingRunner::default());
        assert!(matches!(
            provider.search_tag("   ", 10),
            Err(ProviderError::InvalidOutput { .. })
        ));
        assert!(provider.runner.calls.borrow().is_empty());
    }

    #[test]
    fn no_match_is_an_empty_result() {
        let provider = provider(FakeRunner::ok(fixture("search-none"), Some(NO_MATCH_CODE)));
        assert!(
            provider
                .search("Contoso.NotARealPackage", 10)
                .unwrap()
                .is_empty()
        );
    }

    #[test]
    fn zero_limit_does_not_launch_the_cli() {
        let provider = WingetProvider::new(ExplodingRunner);
        assert!(provider.search("Git.Git", 0).unwrap().is_empty());
    }

    #[test]
    fn unrecognised_output_is_not_mistaken_for_an_empty_result() {
        let provider = provider(FakeRunner::ok("garbage\n", Some(0)));
        assert!(matches!(
            provider.search("Git", 5),
            Err(ProviderError::InvalidOutput { .. })
        ));
    }

    #[test]
    fn details_expose_source_facts_including_the_installer_hash() {
        let provider = provider(FakeRunner::ok(fixture("show-git"), Some(0)));
        let details = provider.details(&git_ref()).unwrap();
        assert_eq!(details.name, "Git");
        assert_eq!(details.version.as_deref(), Some("2.56.1.2"));
        assert_eq!(
            details.publisher.as_deref(),
            Some("The Git Development Community")
        );
        assert_eq!(details.license.as_deref(), Some("GPL-2.0"));
        assert_eq!(
            details.homepage.as_deref(),
            Some("https://gitforwindows.org/")
        );
        assert_eq!(
            details.installer_sha256.as_deref(),
            Some("4666c08263a3d9e2b2631cc27a4b4b4fac67ce9815470b8fe10219dc09bd8b1f")
        );
        let description = details.description.unwrap();
        assert!(description.contains("分布式版本控制系统"));
        assert!(description.contains('\n'));
    }

    #[test]
    fn details_for_a_missing_package_are_not_found() {
        let provider = provider(FakeRunner::ok(
            "No package found matching input criteria.",
            Some(NO_MATCH_CODE),
        ));
        assert_eq!(provider.details(&git_ref()), Err(ProviderError::NotFound));
    }

    #[test]
    fn details_for_another_package_are_rejected() {
        let provider = provider(FakeRunner::ok(fixture("show-git"), Some(0)));
        let other = PackageRef::new(
            ProviderKind::Winget,
            SourceId::new("winget").unwrap(),
            PackageId::new("GitHub.cli").unwrap(),
        );
        assert!(matches!(
            provider.details(&other),
            Err(ProviderError::InvalidOutput { .. })
        ));
    }

    #[test]
    fn inventory_keeps_only_rows_attributed_to_this_source() {
        let text = "\
Name Id      Version  Available Source\r
--------------------------------------\r
Git  Git.Git 2.55.0.2 2.56.1.2  winget\r
Other Other.App 1.0     1.1       msstore\r
Bare Bare.App 1.0\r
";
        let provider = provider(FakeRunner::ok(text, Some(0)));
        let installed = provider.installed().unwrap();
        assert_eq!(installed.len(), 1);
        assert_eq!(installed[0].package.id.as_str(), "Git.Git");
        // The manager's own name is kept: rows show it, and icons are looked up by it.
        assert_eq!(installed[0].display_name.as_deref(), Some("Git"));
        assert_eq!(installed[0].label(), "Git");
        assert_eq!(installed[0].installed_version, "2.55.0.2");
        assert_eq!(installed[0].scope, InstallScope::Unknown);
        assert_eq!(
            installed[0].ownership,
            Ownership::Observed {
                provider: ProviderKind::Winget
            }
        );
    }

    #[test]
    fn captured_inventory_row_with_source_is_parsed() {
        let provider = provider(FakeRunner::ok(fixture("list-git"), Some(0)));
        let installed = provider.installed().unwrap();
        assert_eq!(installed.len(), 1);
        assert_eq!(installed[0].package.id.as_str(), "Git.Git");
    }

    #[test]
    fn inventory_without_a_source_column_is_rejected() {
        let provider = provider(FakeRunner::ok(fixture("list-git-exact"), Some(0)));
        assert!(matches!(
            provider.installed(),
            Err(ProviderError::InvalidOutput { .. })
        ));
    }

    #[test]
    fn an_observed_scope_reaches_the_manager() {
        let user = exact_arguments(OperationKind::Install, &git_ref(), None, InstallScope::User)
            .expect("user scope");
        assert!(contains_pair(&user, "--scope", "user"));

        let machine = exact_arguments(
            OperationKind::Install,
            &git_ref(),
            None,
            InstallScope::Machine,
        )
        .expect("machine scope");
        assert!(contains_pair(&machine, "--scope", "machine"));

        // An unknown scope is not guessed at: the manager decides.
        let unknown = exact_arguments(
            OperationKind::Install,
            &git_ref(),
            None,
            InstallScope::Unknown,
        )
        .expect("unknown scope");
        assert!(!unknown.iter().any(|arg| arg == "--scope"));
    }

    #[test]
    fn a_scoped_store_request_is_refused_instead_of_pretended() {
        let store_ref = PackageRef::new(
            ProviderKind::MsStore,
            SourceId::new("msstore").expect("static source"),
            PackageId::new("9NBLGGH4NNS1").expect("static id"),
        );
        assert!(matches!(
            exact_arguments(
                OperationKind::Install,
                &store_ref,
                None,
                InstallScope::Machine
            ),
            Err(ProviderError::Unsupported { operation })
                if operation.contains("scoped Microsoft Store")
        ));
    }

    #[test]
    fn install_uses_the_exact_source_qualified_identity() {
        let provider = WingetProvider::new(RecordingRunner::default());
        provider
            .install(&git_ref(), Some("2.56.1.2"), InstallScope::Unknown)
            .unwrap();

        let calls = provider.runner.calls.borrow();
        assert_eq!(calls.len(), 1);
        let args = &calls[0].args;
        assert_eq!(args.first().map(String::as_str), Some("install"));
        assert!(contains_pair(args, "--source", "winget"));
        assert!(contains_pair(args, "--id", "Git.Git"));
        assert!(args.iter().any(|arg| arg == "--exact"));
        assert!(contains_pair(args, "--version", "2.56.1.2"));
        assert!(args.iter().any(|arg| arg == "--accept-package-agreements"));
        assert!(args.iter().any(|arg| arg == "--accept-source-agreements"));
        assert_eq!(calls[0].timeout, INSTALL_TIMEOUT);
    }

    #[test]
    fn update_uses_upgrade_and_the_same_exact_identity() {
        let provider = WingetProvider::new(RecordingRunner::default());
        provider
            .update(&git_ref(), None, InstallScope::Unknown)
            .unwrap();

        let calls = provider.runner.calls.borrow();
        let args = &calls[0].args;
        assert_eq!(args.first().map(String::as_str), Some("upgrade"));
        assert!(contains_pair(args, "--source", "winget"));
        assert!(contains_pair(args, "--id", "Git.Git"));
        assert!(!args.iter().any(|arg| arg == "--version"));
    }

    #[test]
    fn uninstall_does_not_accept_package_agreements() {
        let provider = WingetProvider::new(RecordingRunner::default());
        provider
            .uninstall(&git_ref(), InstallScope::Unknown)
            .unwrap();

        let calls = provider.runner.calls.borrow();
        let args = &calls[0].args;
        assert_eq!(args.first().map(String::as_str), Some("uninstall"));
        assert!(args.iter().any(|arg| arg == "--exact"));
        assert!(!args.iter().any(|arg| arg == "--accept-package-agreements"));
        assert!(!args.iter().any(|arg| arg == "--version"));
        assert_eq!(calls[0].timeout, UNINSTALL_TIMEOUT);
    }

    #[test]
    fn the_preview_matches_the_arguments_that_run() {
        let provider = WingetProvider::new(RecordingRunner::default());
        provider
            .install(&git_ref(), Some("2.56.1.2"), InstallScope::Unknown)
            .unwrap();
        let preview = exact_arguments(
            OperationKind::Install,
            &git_ref(),
            Some("2.56.1.2"),
            InstallScope::Unknown,
        )
        .unwrap();

        let calls = provider.runner.calls.borrow();
        assert_eq!(calls[0].args, preview);
        assert_eq!(preview.first().map(String::as_str), Some("install"));
        assert!(contains_pair(&preview, "--version", "2.56.1.2"));
    }

    #[test]
    fn mutations_pin_the_output_locale() {
        let preview = exact_arguments(
            OperationKind::Install,
            &git_ref(),
            None,
            InstallScope::Unknown,
        )
        .unwrap();
        assert!(contains_pair(&preview, "--output-locale", "en-US"));
        let provider = WingetProvider::new(RecordingRunner::default());
        provider
            .install(&git_ref(), None, InstallScope::Unknown)
            .unwrap();
        assert!(contains_pair(
            &provider.runner.calls.borrow()[0].args,
            "--output-locale",
            "en-US"
        ));
    }

    #[test]
    fn details_rejects_a_ref_from_another_source() {
        let provider = WingetProvider::new(RecordingRunner::default());
        let foreign = PackageRef::new(
            ProviderKind::Winget,
            SourceId::new("winget-font").unwrap(),
            PackageId::new("Git.Git").unwrap(),
        );
        let error = provider.details(&foreign).unwrap_err();
        assert!(matches!(error, ProviderError::Unsupported { .. }));
        assert!(provider.runner.calls.borrow().is_empty());
    }

    #[test]
    fn invalid_versions_are_rejected_before_winget_runs() {
        let provider = WingetProvider::new(RecordingRunner::default());
        assert!(matches!(
            provider.install(&git_ref(), Some("   "), InstallScope::Unknown),
            Err(ProviderError::InvalidOutput { .. })
        ));
        assert!(provider.runner.calls.borrow().is_empty());
    }

    #[test]
    fn a_no_match_exit_code_becomes_not_found() {
        let provider = WingetProvider::new(RecordingRunner::with_output(CommandOutput {
            code: Some(NO_MATCH_CODE),
            stdout: String::new(),
            stderr: String::new(),
        }));
        assert_eq!(
            provider
                .install(&git_ref(), None, InstallScope::Unknown)
                .unwrap_err(),
            ProviderError::NotFound
        );
    }

    #[test]
    fn capabilities_include_mutations_but_not_unverified_ones() {
        let provider = provider(FakeRunner::ok(fixture("version"), Some(0)));
        let capabilities = provider.capabilities();
        assert!(capabilities.install);
        assert!(capabilities.update);
        assert!(capabilities.uninstall);
        assert!(capabilities.list_installed);
    }
}
