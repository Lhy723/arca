//! Scoop adapter over the installed PowerShell script.
//!
//! `scoop` ships as a `.cmd` shim plus a PowerShell script; invoking the shim
//! from a process without a shell cannot work, and building a shell command
//! from package names would be an injection risk. Instead a fixed PowerShell
//! bridge receives every dynamic value through environment variables, forces
//! UTF-8 console output, and invokes the Scoop script directly.
//!
//! Install and uninstall are implemented and were exercised on the host; a
//! version pin is refused because Scoop's command line has none, and update
//! checking stays excluded because `scoop status` output has not been verified.

use std::path::{Path, PathBuf};
use std::time::Duration;

use arca_core::{
    AvailableUpdate, CatalogApp, CatalogDetails, InstallScope, InstalledInstance, OperationKind,
    Ownership, PackageId, PackageProvider, PackageRef, ProviderCapabilities, ProviderError,
    ProviderHealth, ProviderKind, ProviderResult, SourceId,
};

use crate::declared_capabilities;
use crate::runner::{CommandOutput, CommandRequest, CommandRunner};
use crate::table::{parse_table, strip_ansi};

const PROBE_TIMEOUT: Duration = Duration::from_secs(15);
const SEARCH_TIMEOUT: Duration = Duration::from_secs(120);
const INFO_TIMEOUT: Duration = Duration::from_secs(60);
const LIST_TIMEOUT: Duration = Duration::from_secs(60);
const MUTATE_TIMEOUT: Duration = Duration::from_secs(10 * 60);

/// Fixed bridge text. No dynamic value is interpolated into the script.
const BRIDGE: &str = "[Console]::OutputEncoding = [System.Text.UTF8Encoding]::new($false); & $env:ARCA_SCOOP_SCRIPT $env:ARCA_SCOOP_COMMAND";
const BRIDGE_WITH_ARGUMENT: &str = "[Console]::OutputEncoding = [System.Text.UTF8Encoding]::new($false); & $env:ARCA_SCOOP_SCRIPT $env:ARCA_SCOOP_COMMAND $env:ARCA_SCOOP_ARGUMENT";

/// Paths needed to invoke Scoop. Discovery is separate from the adapter so the
/// adapter stays testable without a real installation.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ScoopInstallation {
    pub powershell: PathBuf,
    pub script: PathBuf,
}

impl ScoopInstallation {
    pub fn discover() -> Option<Self> {
        let root = std::env::var_os("SCOOP").map(PathBuf::from).or_else(|| {
            std::env::var_os("USERPROFILE").map(|profile| PathBuf::from(profile).join("scoop"))
        })?;
        let script = root
            .join("apps")
            .join("scoop")
            .join("current")
            .join("bin")
            .join("scoop.ps1");
        let powershell = std::env::var_os("SystemRoot").map(|system| {
            PathBuf::from(system)
                .join("System32")
                .join("WindowsPowerShell")
                .join("v1.0")
                .join("powershell.exe")
        })?;
        Self::from_paths(powershell, script)
    }

    fn from_paths(powershell: PathBuf, script: PathBuf) -> Option<Self> {
        if powershell.is_file() && script.is_file() {
            Some(Self { powershell, script })
        } else {
            None
        }
    }
}

/// Read-only Scoop adapter.
#[derive(Clone, Debug)]
pub struct ScoopProvider<R> {
    runner: R,
    installation: ScoopInstallation,
}

impl<R: CommandRunner> ScoopProvider<R> {
    pub fn new(runner: R, installation: ScoopInstallation) -> Self {
        Self {
            runner,
            installation,
        }
    }

    fn command(&self, command: &str, argument: Option<&str>, timeout: Duration) -> CommandRequest {
        let bridge = if argument.is_some() {
            BRIDGE_WITH_ARGUMENT
        } else {
            BRIDGE
        };
        let request = CommandRequest::new(path_text(self.installation.powershell.as_path()))
            .args(["-NoProfile", "-NonInteractive", "-Command", bridge])
            .with_env(
                "ARCA_SCOOP_SCRIPT",
                path_text(self.installation.script.as_path()),
            )
            .with_env("ARCA_SCOOP_COMMAND", command)
            .with_timeout(timeout);
        match argument {
            Some(argument) => request.with_env("ARCA_SCOOP_ARGUMENT", argument),
            None => request,
        }
    }

    fn run_text(
        &self,
        command: &str,
        argument: Option<&str>,
        timeout: Duration,
    ) -> ProviderResult<String> {
        let output = self.runner.run(&self.command(command, argument, timeout))?;
        require_success(&output)?;
        Ok(strip_ansi(&output.stdout))
    }

    fn app_from_row(&self, row: &[&str]) -> ProviderResult<CatalogApp> {
        let name = required_cell(row, 0)?;
        let version = required_cell(row, 1)?;
        let bucket = required_cell(row, 2)?;
        let package = PackageRef::new(
            ProviderKind::Scoop,
            source(&bucket)?,
            PackageId::new(&name).map_err(|error| ProviderError::InvalidOutput {
                reason: format!("invalid package id: {error}"),
            })?,
        );
        let app = CatalogApp::new(&name, vec![package]).map_err(|error| {
            ProviderError::InvalidOutput {
                reason: format!("invalid catalog app: {error}"),
            }
        })?;
        Ok(app.with_version(version))
    }

    /// Runs one mutating Scoop command against a single package.
    ///
    /// Scoop installs and removes without a separate consent prompt of its own; the
    /// caller already holds user consent for exactly this package. Pinning a version
    /// is not supported by Scoop's command line, so it is refused rather than silently
    /// ignored: installing a different version than the user approved would be a
    /// consent violation.
    fn mutate(
        &self,
        kind: OperationKind,
        package: &PackageRef,
        version: Option<&str>,
    ) -> ProviderResult<()> {
        let arguments = exact_arguments(kind, package, version)?;
        self.run_text(&arguments[0], Some(&arguments[1]), MUTATE_TIMEOUT)?;
        Ok(())
    }
}

impl<R: CommandRunner> PackageProvider for ScoopProvider<R> {
    fn kind(&self) -> ProviderKind {
        ProviderKind::Scoop
    }

    fn capabilities(&self) -> ProviderCapabilities {
        declared_capabilities(ProviderKind::Scoop)
    }

    fn health(&self) -> ProviderResult<ProviderHealth> {
        // A missing installation is reported by discovery, not by a failed
        // command; a failing command is a real error worth surfacing.
        let text = self.run_text("--version", None, PROBE_TIMEOUT)?;
        match parse_version(&text) {
            Some(version) => Ok(ProviderHealth::Ready {
                version: Some(version),
            }),
            None => Ok(ProviderHealth::Broken {
                reason: "scoop did not report a version".to_owned(),
            }),
        }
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
        let text = self.run_text("search", Some(query), SEARCH_TIMEOUT)?;
        let lower = text.to_lowercase();
        if lower.contains("no matches found") || lower.contains("no results found") {
            return Ok(Vec::new());
        }
        let tables = crate::table::parse_tables(&text, &["Name", "Version", "Source"]);
        let mut apps = Vec::new();
        for row in tables.into_iter().flatten() {
            apps.push(self.app_from_row(&row)?);
            if apps.len() == limit {
                break;
            }
        }
        Ok(apps)
    }

    fn details(&self, package: &PackageRef) -> ProviderResult<CatalogDetails> {
        if package.provider != ProviderKind::Scoop {
            return Err(ProviderError::Unsupported {
                operation: "details for a package from another provider",
            });
        }
        let query = qualified(package)?;
        let text = self.run_text("info", Some(&query), INFO_TIMEOUT)?;
        let fields = parse_fields(&text)?;
        // `scoop-info.ps1` reports the owning bucket as `Source`; without it the
        // answer may describe a same-id manifest from another bucket.
        match field(&fields, "Source") {
            Some(bucket) if bucket == package.source.as_str() => {}
            Some(bucket) => {
                return Err(ProviderError::InvalidOutput {
                    reason: format!(
                        "manifest is in bucket {bucket}, not the requested {}",
                        package.source
                    ),
                });
            }
            None => {
                return Err(ProviderError::InvalidOutput {
                    reason: "info output has no Source field".to_owned(),
                });
            }
        }
        let name = field(&fields, "Name").unwrap_or_default();
        if name.trim().is_empty() {
            return Err(ProviderError::InvalidOutput {
                reason: "info output has no Name field".to_owned(),
            });
        }
        Ok(CatalogDetails {
            package: package.clone(),
            name: name.to_owned(),
            version: field(&fields, "Version").map(str::to_owned),
            publisher: None,
            description: field(&fields, "Description").map(str::to_owned),
            homepage: field(&fields, "Website").map(str::to_owned),
            license: field(&fields, "License").map(str::to_owned),
            installer_sha256: None,
            store_product_id: None,
        })
    }

    fn installed(&self) -> ProviderResult<Vec<InstalledInstance>> {
        let text = self.run_text("list", None, LIST_TIMEOUT)?;
        // Scoop wording varies by version: "There aren't any apps installed."
        if text.to_lowercase().contains("any apps installed") {
            return Ok(Vec::new());
        }
        let Some(rows) = installed_rows(&text) else {
            if text.trim().is_empty() {
                return Ok(Vec::new());
            }
            return Err(ProviderError::InvalidOutput {
                reason: "no installed-apps table found".to_owned(),
            });
        };
        let mut instances = Vec::new();
        for row in rows {
            // A broken app prints `Install failed` in the Info column and has no
            // Source; it must not hide the healthy installations around it.
            let failed = row.iter().any(|cell| cell.contains("Install failed"));
            let bucket = row.get(2).map(|cell| cell.trim()).unwrap_or_default();
            if failed || bucket.is_empty() {
                continue;
            }
            let name = required_cell(&row, 0)?;
            let version = required_cell(&row, 1)?;
            let scope = if row.iter().any(|cell| cell.contains("Global install")) {
                InstallScope::Machine
            } else {
                InstallScope::User
            };
            instances.push(InstalledInstance {
                package: PackageRef::new(
                    ProviderKind::Scoop,
                    source(bucket)?,
                    PackageId::new(&name).map_err(|error| ProviderError::InvalidOutput {
                        reason: format!("invalid package id: {error}"),
                    })?,
                ),
                installed_version: version,
                scope,
                ownership: Ownership::Observed {
                    provider: ProviderKind::Scoop,
                },
            });
        }
        Ok(instances)
    }

    fn updates(&self) -> ProviderResult<Vec<AvailableUpdate>> {
        Err(ProviderError::Unsupported {
            operation: "update checking through Scoop",
        })
    }

    fn install(&self, package: &PackageRef, version: Option<&str>) -> ProviderResult<()> {
        self.mutate(OperationKind::Install, package, version)
    }

    fn update(&self, package: &PackageRef, version: Option<&str>) -> ProviderResult<()> {
        self.mutate(OperationKind::Update, package, version)
    }

    fn uninstall(&self, package: &PackageRef) -> ProviderResult<()> {
        self.mutate(OperationKind::Uninstall, package, None)
    }
}

fn required_cell(row: &[&str], index: usize) -> ProviderResult<String> {
    match row.get(index).map(|cell| cell.trim()) {
        Some(cell) if !cell.is_empty() => Ok(cell.to_owned()),
        _ => Err(ProviderError::InvalidOutput {
            reason: format!("table row is missing column {index}"),
        }),
    }
}

/// Parses `scoop list` rows, preferring the wide header that carries the Info
/// column and falling back when PowerShell omitted the all-empty columns.
fn installed_rows(text: &str) -> Option<Vec<Vec<&str>>> {
    for expected in [
        &["Name", "Version", "Source", "Updated", "Info"][..],
        &["Name", "Version", "Source", "Updated"][..],
        &["Name", "Version", "Source"][..],
    ] {
        if let Some(rows) = parse_table(text, expected) {
            return Some(rows);
        }
    }
    None
}

/// `<bucket>/<id>`, refusing bucket names Scoop would misparse.
/// The arguments Arca passes to the Scoop script for one request.
///
/// `scoop install <id>` resolves the id by bucket order, so consent for
/// `main/tool` could install `extras/tool`: the manifest is qualified with the
/// source the user approved. Scoop's command line has no version pin, so a
/// pinned request is refused rather than silently installed at another version.
pub fn exact_arguments(
    kind: OperationKind,
    package: &PackageRef,
    version: Option<&str>,
) -> ProviderResult<Vec<String>> {
    if version.is_some() {
        return Err(ProviderError::Unsupported {
            operation: "version-pinned Scoop operations",
        });
    }
    let (subcommand, argument) = match kind {
        OperationKind::Install => ("install", qualified(package)?),
        OperationKind::Update => ("update", package.id.as_str().to_owned()),
        OperationKind::Uninstall => ("uninstall", package.id.as_str().to_owned()),
    };
    Ok(vec![subcommand.to_owned(), argument])
}

fn qualified(package: &PackageRef) -> ProviderResult<String> {
    let bucket = package.source.as_str();
    if bucket.is_empty()
        || !bucket.chars().all(|character| {
            character.is_ascii_alphanumeric() || matches!(character, '-' | '_' | '.')
        })
    {
        return Err(ProviderError::InvalidOutput {
            reason: format!("bucket name {bucket:?} is not a plain Scoop bucket name"),
        });
    }
    Ok(format!("{bucket}/{}", package.id))
}

fn source(bucket: &str) -> ProviderResult<SourceId> {
    SourceId::new(bucket).map_err(|error| ProviderError::InvalidOutput {
        reason: format!("invalid bucket name: {error}"),
    })
}

fn parse_fields(text: &str) -> ProviderResult<Vec<(String, String)>> {
    let mut fields: Vec<(String, String)> = Vec::new();
    for line in text.lines().map(|line| line.trim_end_matches('\r')) {
        if line.trim().is_empty() {
            continue;
        }
        if let Some(continuation) = line.strip_prefix("  ") {
            let Some((_, value)) = fields.last_mut() else {
                return Err(ProviderError::InvalidOutput {
                    reason: format!("continuation without a field: {line}"),
                });
            };
            value.push('\n');
            value.push_str(continuation.trim_end());
            continue;
        }
        let Some((key, value)) = line.split_once(':') else {
            return Err(ProviderError::InvalidOutput {
                reason: format!("unexpected info line: {line}"),
            });
        };
        fields.push((key.trim().to_owned(), value.trim().to_owned()));
    }
    Ok(fields)
}

fn field<'a>(fields: &'a [(String, String)], key: &str) -> Option<&'a str> {
    fields
        .iter()
        .find(|(name, _)| name == key)
        .map(|(_, value)| value.as_str())
}

fn parse_version(text: &str) -> Option<String> {
    for line in text.lines().map(str::trim) {
        if let Some(rest) = line.strip_prefix("Current Scoop version:") {
            let version = rest.trim().trim_start_matches(['v', 'V']);
            if !version.is_empty() {
                return Some(version.to_owned());
            }
        }
        let Some(token) = line.split_whitespace().next() else {
            continue;
        };
        let token = token.trim_start_matches(['v', 'V']);
        if token.chars().next().is_some_and(|c| c.is_ascii_digit())
            && token.contains('.')
            && !line.contains(':')
        {
            return Some(token.to_owned());
        }
    }
    None
}

fn require_success(output: &CommandOutput) -> ProviderResult<()> {
    if output.code == Some(0) {
        return Ok(());
    }
    Err(ProviderError::Unavailable {
        reason: format!(
            "scoop exited with {:?}: {}",
            output.code,
            first_reported_line(output)
        ),
    })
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

fn path_text(path: &Path) -> String {
    path.to_string_lossy().into_owned()
}

#[cfg(test)]
mod tests {
    use std::cell::RefCell;

    use super::*;

    #[derive(Debug)]
    struct FakeRunner {
        output: CommandOutput,
        error: Option<ProviderError>,
        calls: RefCell<Vec<CommandRequest>>,
    }

    impl FakeRunner {
        fn ok(stdout: &str) -> Self {
            Self {
                output: CommandOutput {
                    code: Some(0),
                    stdout: stdout.to_owned(),
                    stderr: String::new(),
                },
                error: None,
                calls: RefCell::new(Vec::new()),
            }
        }
    }

    impl CommandRunner for FakeRunner {
        fn run(&self, request: &CommandRequest) -> ProviderResult<CommandOutput> {
            self.calls.borrow_mut().push(request.clone());
            match &self.error {
                Some(error) => Err(error.clone()),
                None => Ok(self.output.clone()),
            }
        }
    }

    fn installation() -> ScoopInstallation {
        ScoopInstallation {
            powershell: PathBuf::from(r"C:\Windows\System32\WindowsPowerShell\v1.0\powershell.exe"),
            script: PathBuf::from(r"C:\Users\me\scoop\apps\scoop\current\bin\scoop.ps1"),
        }
    }

    fn provider(runner: FakeRunner) -> ScoopProvider<FakeRunner> {
        ScoopProvider::new(runner, installation())
    }

    #[test]
    fn search_parses_every_bucket_table() {
        let output = "Results from local buckets...\n\n\
                      Name  Version  Source  Binaries\n----  -------  ------  --------\n\
                      git   2.51.0   main\n\n\
                      Results from other known buckets...\n\n\
                      Name  Version  Source\n----  -------  ------\n\
                      git   2.51.0   extras\n";
        let apps = provider(FakeRunner::ok(output)).search("git", 10).unwrap();
        assert_eq!(apps.len(), 2);
        assert_eq!(apps[0].refs()[0].source.as_str(), "main");
        assert_eq!(apps[1].refs()[0].source.as_str(), "extras");
        assert_eq!(apps[0].version(), Some("2.51.0"));
    }

    #[test]
    fn empty_search_returns_no_results() {
        let apps = provider(FakeRunner::ok("No matches found.\n"))
            .search("nothing", 10)
            .unwrap();
        assert!(apps.is_empty());
    }

    #[test]
    fn command_passes_dynamic_values_through_environment() {
        let provider = provider(FakeRunner::ok("git 2.51.0 main\n"));
        let _ = provider.search("git; Remove-Item C:\\ -Recurse", 10);
        let calls = provider.runner.calls.borrow();
        let request = &calls[0];
        assert_eq!(request.args[0], "-NoProfile");
        assert!(request.args.iter().all(|arg| !arg.contains("Remove-Item")));
        assert!(request.env.iter().any(|(key, value)| {
            key == "ARCA_SCOOP_ARGUMENT" && value == "git; Remove-Item C:\\ -Recurse"
        }));
    }

    fn brotli() -> PackageRef {
        PackageRef::new(
            ProviderKind::Scoop,
            SourceId::new("main").expect("static source id"),
            PackageId::new("brotli").expect("static package id"),
        )
    }

    #[test]
    fn install_passes_the_package_id_through_the_environment() {
        let provider = provider(FakeRunner::ok("Installing 'brotli' (1.1.0).\n"));
        provider.install(&brotli(), None).unwrap();
        let calls = provider.runner.calls.borrow();
        let request = &calls[0];
        assert!(
            request
                .env
                .iter()
                .any(|(key, value)| { key == "ARCA_SCOOP_COMMAND" && value == "install" })
        );
        assert!(
            request
                .env
                .iter()
                .any(|(key, value)| { key == "ARCA_SCOOP_ARGUMENT" && value == "main/brotli" })
        );
        assert!(request.args.iter().all(|arg| !arg.contains("brotli")));
        assert_eq!(request.timeout, MUTATE_TIMEOUT);
    }

    #[test]
    fn update_and_uninstall_use_their_scoop_commands() {
        let provider = provider(FakeRunner::ok("done\n"));
        provider.update(&brotli(), None).unwrap();
        provider.uninstall(&brotli()).unwrap();
        let calls = provider.runner.calls.borrow();
        assert!(
            calls[0]
                .env
                .iter()
                .any(|(key, value)| key == "ARCA_SCOOP_COMMAND" && value == "update")
        );
        assert!(
            calls[1]
                .env
                .iter()
                .any(|(key, value)| key == "ARCA_SCOOP_COMMAND" && value == "uninstall")
        );
    }

    #[test]
    fn a_pinned_version_is_refused_before_any_command_runs() {
        let provider = provider(FakeRunner::ok("done\n"));
        let error = provider.install(&brotli(), Some("1.0.9")).unwrap_err();
        assert!(matches!(error, ProviderError::Unsupported { .. }));
        assert!(provider.runner.calls.borrow().is_empty());
    }

    #[test]
    fn scoop_advertises_the_mutations_verified_on_the_host() {
        let capabilities = provider(FakeRunner::ok("")).capabilities();
        assert!(capabilities.install);
        assert!(!capabilities.update);
        assert!(capabilities.uninstall);
        assert!(!capabilities.check_updates);
    }

    #[test]
    fn installed_parses_version_and_bucket() {
        let output = "Installed apps:\n\nName  Version  Source  Updated\n----  -------  ------  -------\n\
                      git   2.51.0   main    2026-12-01\n";
        let instances = provider(FakeRunner::ok(output)).installed().unwrap();
        assert_eq!(instances.len(), 1);
        assert_eq!(instances[0].installed_version, "2.51.0");
        assert_eq!(instances[0].package.source.as_str(), "main");
        assert_eq!(instances[0].scope, InstallScope::User);
    }

    #[test]
    fn empty_inventory_is_distinguished_from_a_failure() {
        let instances = provider(FakeRunner::ok("WARN  There aren't any apps installed.\n"))
            .installed()
            .unwrap();
        assert!(instances.is_empty());
    }

    #[test]
    fn info_rejects_a_manifest_from_another_bucket() {
        let output = "Name: git\nDescription: distro\nVersion: 2.51.0\nSource: extras\nWebsite: https://git-scm.com\n";
        let package = PackageRef::new(
            ProviderKind::Scoop,
            SourceId::new("main").unwrap(),
            PackageId::new("git").unwrap(),
        );
        let error = provider(FakeRunner::ok(output))
            .details(&package)
            .unwrap_err();
        assert!(matches!(error, ProviderError::InvalidOutput { .. }));
    }

    #[test]
    fn info_parses_metadata() {
        let output = "Name: git\nDescription: Distributed version control\nVersion: 2.51.0\n\
                      Source: main\nWebsite: https://git-scm.com\nLicense: GPL-2.0\n";
        let package = PackageRef::new(
            ProviderKind::Scoop,
            SourceId::new("main").unwrap(),
            PackageId::new("git").unwrap(),
        );
        let details = provider(FakeRunner::ok(output)).details(&package).unwrap();
        assert_eq!(details.name, "git");
        assert_eq!(details.version.as_deref(), Some("2.51.0"));
        assert_eq!(details.homepage.as_deref(), Some("https://git-scm.com"));
    }

    #[test]
    fn info_without_a_source_field_is_refused() {
        let output = "Name: git\nVersion: 2.51.0\nWebsite: https://git-scm.com\n";
        let package = PackageRef::new(
            ProviderKind::Scoop,
            SourceId::new("main").unwrap(),
            PackageId::new("git").unwrap(),
        );
        let error = provider(FakeRunner::ok(output))
            .details(&package)
            .unwrap_err();
        assert!(matches!(error, ProviderError::InvalidOutput { .. }));
    }

    #[test]
    fn info_is_requested_with_the_bucket_qualifier() {
        let output = "Name: git\nVersion: 2.51.0\nSource: main\n";
        let package = PackageRef::new(
            ProviderKind::Scoop,
            SourceId::new("main").unwrap(),
            PackageId::new("git").unwrap(),
        );
        let provider = provider(FakeRunner::ok(output));
        let _ = provider.details(&package).unwrap();
        let calls = provider.runner.calls.borrow();
        assert!(
            calls[0]
                .env
                .iter()
                .any(|(key, value)| key == "ARCA_SCOOP_ARGUMENT" && value == "main/git")
        );
    }

    #[test]
    fn installed_reads_scope_and_skips_failed_installs() {
        let output = "Installed apps:\n\nName     Version  Source  Updated     Info\n----     -------  ------  ----------  ----\n\
                      git      2.51.0   main    2026-12-01  Global install\n\
                      broken   1.0.0            2026-12-02  Install failed\n\
                      ripgrep  14.1.0   main    2026-12-03\n";
        let instances = provider(FakeRunner::ok(output)).installed().unwrap();
        assert_eq!(instances.len(), 2);
        assert_eq!(instances[0].installed_version, "2.51.0");
        assert_eq!(instances[0].scope, InstallScope::Machine);
        assert_eq!(instances[1].package.id.as_str(), "ripgrep");
        assert_eq!(instances[1].scope, InstallScope::User);
    }

    #[test]
    fn health_reports_the_scoop_version() {
        let health = provider(FakeRunner::ok(
            "Current Scoop version:\n  v0.6.0 - Released\n",
        ))
        .health()
        .unwrap();
        assert_eq!(
            health,
            ProviderHealth::Ready {
                version: Some("0.6.0".to_owned())
            }
        );
    }

    #[test]
    fn failed_command_is_unavailable() {
        let mut runner = FakeRunner::ok("");
        runner.output.code = Some(1);
        runner.output.stderr = "boom".to_owned();
        let error = provider(runner).health().unwrap_err();
        assert!(matches!(error, ProviderError::Unavailable { .. }));
    }
}
