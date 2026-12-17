//! Headless maintenance pass shared by tray and scheduled modes.
//!
//! The pass re-reads preferences, checks observed updates, evaluates the policy
//! immediately before each mutation and records every decision. It never waits
//! for a prompt and never retries a mutation.

use std::collections::BTreeSet;
use std::path::PathBuf;

use arca_core::PackageProvider;
use arca_core::report::redact_path;
use arca_core::{
    Consent, InstalledInstance, JobState, OperationKind, OperationRequest, PackageRef,
    UpdateInteractions, UpdatePolicy,
};
use arca_providers::{SystemCommandRunner, WingetProvider};
use arca_service::OperationService;
use arca_storage::{PreferenceStore, Preferences, StorageError};

use crate::audit::{AuditLog, AuditRecord};
use crate::claim::{self, PassClaim};
use crate::plan::{self, PlannedUpdate};

/// Options for one maintenance pass.
#[derive(Clone, Copy, Debug, Default)]
pub struct WorkerOptions {
    /// Decides and records everything but runs no provider mutation.
    pub dry_run: bool,
}

/// Why a pass produced no work.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum PassOutcome {
    /// Another process holds the pass claim.
    AlreadyRunning,
    /// Automatic installation is switched off in preferences.
    Disabled,
    /// The pass ran; every row was decided.
    Ran(Vec<PlannedUpdate>),
    /// The pass stopped on an infrastructure error.
    Failed(String),
}

/// Result of one pass for logging and tests.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct PassReport {
    pub outcome: PassOutcome,
    pub executed: Vec<AuditRecord>,
}

/// Runs one maintenance pass with the host paths for preferences, lock and log.
pub fn run_pass(options: WorkerOptions) -> PassReport {
    let paths = match PassPaths::discover() {
        Ok(paths) => paths,
        Err(error) => return failed(error),
    };
    run_pass_at(options, &paths)
}

/// Pass entry point with explicit paths, so tests never touch the host profile.
/// Takes the same claim a maintenance pass takes, for a foreground mutation.
///
/// Interactive installs, updates and uninstalls must not run while a pass is
/// mutating the same machine, and a pass must not start while one is running.
/// `None` means another Arca process holds the claim. The caller keeps the
/// returned claim until its mutation and reconciliation finish.
pub fn acquire_mutation_lock(paths: &PassPaths) -> Result<Option<PassClaim>, StorageError> {
    PassClaim::acquire(&paths.claim, claim::now_unix())
}

pub fn run_pass_at(options: WorkerOptions, paths: &PassPaths) -> PassReport {
    run_pass_with(WingetProvider::new(SystemCommandRunner), options, paths)
}

/// Pass entry point for any provider, so tests can exercise the full flow
/// (claim, policy, execution, reconciliation, audit) without a live manager.
pub fn run_pass_with<P: PackageProvider + Clone>(
    provider: P,
    options: WorkerOptions,
    paths: &PassPaths,
) -> PassReport {
    run_pass_with_interactions(provider, &unknown_interactions, options, paths)
}

/// Runs a pass with interaction facts supplied by `interactions`.
///
/// No installed provider can say whether an update needs a prompt, elevation,
/// new terms or a closed app, so the real pass uses [`unknown_interactions`]
/// and skips every update it cannot prove quiet. This seam exists for tests and
/// for a future provider that can declare those facts.
pub fn run_pass_with_interactions<P: PackageProvider + Clone>(
    provider: P,
    interactions: &dyn Fn(&InstalledInstance) -> UpdateInteractions,
    options: WorkerOptions,
    paths: &PassPaths,
) -> PassReport {
    let claim = match PassClaim::acquire(&paths.claim, claim::now_unix()) {
        Ok(Some(claim)) => claim,
        Ok(None) => {
            return PassReport {
                outcome: PassOutcome::AlreadyRunning,
                executed: Vec::new(),
            };
        }
        Err(error) => return failed(error),
    };

    let preferences = match load_preferences(&paths.preferences) {
        Ok(preferences) => preferences,
        Err(error) => {
            let _ = claim.release();
            return failed(error);
        }
    };
    let policy = preferences.update_policy().clone();
    if !policy.automatic_install() {
        // The pass did nothing because the policy says so. That is a decision
        // the user has to be able to see afterwards, or a registered task that
        // never acts is indistinguishable from a broken one.
        let now_unix = claim::now_unix();
        let record = AuditRecord::for_device(
            format!("pass-disabled-{now_unix}"),
            "Automatic updates",
            JobState::Waiting,
            "Automatic installation is off.",
        )
        .at(now_unix);
        let recorded = paths.audit.append(&record);
        let _ = claim.release();
        let executed = match recorded {
            Ok(()) => Vec::new(),
            Err(error) => return failed(error),
        };
        return PassReport {
            outcome: PassOutcome::Disabled,
            executed,
        };
    }

    check_and_apply(
        provider,
        interactions,
        options,
        &paths.preferences,
        &paths.audit,
        claim,
        &policy,
    )
}

/// Runs every planned entry, re-reading preferences and the clock immediately
/// before each mutation and appending each decision to the audit log as it is
/// made, so a crash keeps the record of what already ran.
fn check_and_apply<P: PackageProvider + Clone>(
    provider: P,
    interactions: &dyn Fn(&InstalledInstance) -> UpdateInteractions,
    options: WorkerOptions,
    preferences_path: &std::path::Path,
    audit: &AuditLog,
    mut claim: PassClaim,
    policy: &UpdatePolicy,
) -> PassReport {
    let service = OperationService::new(provider.clone());
    let mut executed = Vec::new();

    // A previous pass may have been interrupted between recording that an
    // update started and recording how it ended. Decide those from the device
    // now, before planning anything new.
    match reconcile_interrupted(&provider, audit, claim::now_unix()) {
        Ok(records) => executed.extend(records),
        Err(error) => {
            let _ = claim.release();
            return PassReport {
                outcome: PassOutcome::Failed(error),
                executed,
            };
        }
    }

    let updates = match provider.updates() {
        Ok(updates) => updates,
        Err(error) => {
            let _ = claim.release();
            return failed(error);
        }
    };
    let planned = plan::plan(&updates, policy, minute_of_day(), interactions);
    let mut seen: BTreeSet<String> = BTreeSet::new();

    for entry in &planned {
        if let Err(error) = claim.refresh() {
            let _ = claim.release();
            return PassReport {
                outcome: PassOutcome::Failed(error.to_string()),
                executed,
            };
        }
        let now_unix = claim::now_unix();
        if !entry.is_allowed() {
            let record = skip_record(entry, now_unix);
            if let Err(error) = audit.append(&record) {
                executed.push(record);
                return failed_after(error, executed, claim);
            }
            executed.push(record);
            continue;
        }
        if options.dry_run {
            let record = dry_run_record(entry, now_unix);
            if let Err(error) = audit.append(&record) {
                executed.push(record);
                return failed_after(error, executed, claim);
            }
            executed.push(record);
            continue;
        }

        // The policy may have changed while earlier updates ran: reload it and
        // re-evaluate this entry against the current window before mutating.
        let current = match load_preferences(preferences_path) {
            Ok(preferences) => preferences,
            Err(error) => {
                let _ = claim.release();
                return PassReport {
                    outcome: PassOutcome::Failed(error.to_string()),
                    executed,
                };
            }
        };
        let Some(entry) = reevaluate(current.update_policy(), entry, interactions) else {
            continue;
        };
        if !entry.is_allowed() {
            let record = skip_record(&entry, now_unix);
            if let Err(error) = audit.append(&record) {
                executed.push(record);
                return failed_after(error, executed, claim);
            }
            executed.push(record);
            continue;
        }
        if !seen.insert(target_key(&entry.update.instance)) {
            let record = refused_record(
                &entry,
                now_unix,
                "the same installation appeared twice in one listing",
            );
            if let Err(error) = audit.append(&record) {
                executed.push(record);
                return failed_after(error, executed, claim);
            }
            executed.push(record);
            continue;
        }
        // The listing is a snapshot: another manager or the user may have
        // changed the installation since. Re-read it right before mutating.
        match recheck(&provider, &entry) {
            Ok(None) => {}
            Ok(Some(reason)) => {
                let record = refused_record(&entry, now_unix, &reason);
                if let Err(error) = audit.append(&record) {
                    executed.push(record);
                    return failed_after(error, executed, claim);
                }
                executed.push(record);
                continue;
            }
            Err(error) => {
                let record = failed_record(&entry, now_unix, &error.to_string());
                if let Err(write_error) = audit.append(&record) {
                    executed.push(record);
                    return failed_after(write_error, executed, claim);
                }
                executed.push(record);
                continue;
            }
        }
        match apply_one(&service, &entry, now_unix, audit) {
            Ok(record) => executed.push(record),
            Err(error) => {
                return failed_after(error, executed, claim);
            }
        }
    }

    let _ = claim.release();
    PassReport {
        outcome: PassOutcome::Ran(planned),
        executed,
    }
}

/// The durable identity of one mutation attempt.
fn job_id(entry: &PlannedUpdate, now_unix: u64) -> String {
    format!(
        "update-{}-{now_unix}",
        entry.update.instance.package.id.as_str()
    )
}

/// A key that names one installation, whatever the offered version is.
fn target_key(instance: &InstalledInstance) -> String {
    format!(
        "{}|{}|{}",
        instance.package.provider.as_str(),
        instance.package.source.as_str(),
        instance.package.id.as_str()
    )
}

/// Reads the provider again and says why this entry may no longer be applied.
///
/// `None` means the same installation still offers the same version from the
/// same installed version, so the request the plan built is still true.
fn recheck<P: PackageProvider>(
    provider: &P,
    entry: &PlannedUpdate,
) -> Result<Option<String>, arca_core::ProviderError> {
    let observed = provider.updates()?;
    let key = target_key(&entry.update.instance);
    let Some(fresh) = observed
        .iter()
        .find(|update| target_key(&update.instance) == key)
    else {
        return Ok(Some("the update is no longer offered".to_owned()));
    };
    if fresh.available_version != entry.update.available_version {
        return Ok(Some(format!(
            "the offered version changed from {} to {}",
            entry.update.available_version, fresh.available_version
        )));
    }
    if fresh.instance.installed_version != entry.update.instance.installed_version {
        return Ok(Some(format!(
            "the installed version changed from {} to {}",
            entry.update.instance.installed_version, fresh.instance.installed_version
        )));
    }
    Ok(None)
}

fn apply_one<P: PackageProvider + Clone>(
    service: &OperationService<P>,
    entry: &PlannedUpdate,
    now_unix: u64,
    audit: &AuditLog,
) -> Result<AuditRecord, StorageError> {
    let update = &entry.update;
    let instance = &update.instance;
    let package = &instance.package;
    let id = job_id(entry, now_unix);
    // Persist the attempt before the device can change: a crash between here
    // and the outcome leaves this record, and the next pass reconciles it
    // against what the machine actually shows.
    audit.append(
        &AuditRecord::for_package(
            id.clone(),
            Some(OperationKind::Update),
            package,
            Some(update.available_version.as_str()),
            JobState::Running,
            Some("the pass started this update and did not record how it ended"),
        )
        .at(now_unix),
    )?;

    let request = OperationRequest {
        kind: OperationKind::Update,
        target: package.clone(),
        version: Some(update.available_version.clone()),
        scope: instance.scope,
    };
    let consent = Consent::grant(&request);
    let record = match service.execute(&request, &consent) {
        Ok(outcome) => AuditRecord::for_package(
            id,
            Some(OperationKind::Update),
            package,
            Some(update.available_version.as_str()),
            outcome.state,
            outcome.message.as_deref().map(redact_path).as_deref(),
        )
        .at(now_unix),
        Err(error) => AuditRecord::for_package(
            id,
            Some(OperationKind::Update),
            package,
            Some(update.available_version.as_str()),
            JobState::Failed,
            Some(&redact_path(&error.to_string())),
        )
        .at(now_unix),
    };
    audit.append(&record)?;
    Ok(record)
}

/// Closes attempts a previous pass left open, using the device as evidence.
fn reconcile_interrupted<P: PackageProvider>(
    provider: &P,
    audit: &AuditLog,
    now_unix: u64,
) -> Result<Vec<AuditRecord>, String> {
    let records = audit.records().map_err(|error| error.to_string())?;
    let terminal: std::collections::BTreeSet<&str> = records
        .iter()
        .filter(|record| record.state.as_str() != JobState::Running.as_str())
        .map(|record| record.id.as_str())
        .collect();
    let interrupted: Vec<&AuditRecord> = records
        .iter()
        .filter(|record| {
            record.state.as_str() == JobState::Running.as_str()
                && !terminal.contains(record.id.as_str())
        })
        .collect();
    if interrupted.is_empty() {
        return Ok(Vec::new());
    }
    let installed = provider.installed().map_err(|error| error.to_string())?;
    let mut reconciled = Vec::new();
    for record in interrupted {
        let (Some(provider_kind), Some(source), Some(package_id)) = (
            record.provider_kind(),
            record.source_id(),
            arca_core::PackageId::new(record.package.clone()).ok(),
        ) else {
            continue;
        };
        let package = PackageRef::new(provider_kind, source, package_id);
        let seen = installed
            .iter()
            .find(|instance| target_key(instance) == target_key_of(&package));
        let (state, message) = match (seen, record.version.as_deref()) {
            (Some(instance), Some(version)) if instance.installed_version == version => (
                JobState::Succeeded,
                format!("reconciled after an interrupted pass: the device shows {version}"),
            ),
            (Some(instance), _) => (
                JobState::Failed,
                format!(
                    "reconciled after an interrupted pass: the device still shows {}",
                    instance.installed_version
                ),
            ),
            (None, _) => (
                JobState::Failed,
                "reconciled after an interrupted pass: nothing is installed".to_owned(),
            ),
        };
        let record = AuditRecord::for_package(
            record.id.clone(),
            Some(OperationKind::Update),
            &package,
            record.version.as_deref(),
            state,
            Some(&message),
        )
        .at(now_unix);
        audit.append(&record).map_err(|error| error.to_string())?;
        reconciled.push(record);
    }
    Ok(reconciled)
}

fn target_key_of(package: &PackageRef) -> String {
    format!(
        "{}|{}|{}",
        package.provider.as_str(),
        package.source.as_str(),
        package.id.as_str()
    )
}

/// Records a decision not to mutate, with the reason read from the device.
fn refused_record(entry: &PlannedUpdate, now_unix: u64, reason: &str) -> AuditRecord {
    let package = &entry.update.instance.package;
    AuditRecord::for_package(
        format!("skip-{}-{now_unix}", package.id.as_str()),
        None,
        package,
        Some(entry.update.available_version.as_str()),
        JobState::Waiting,
        Some(reason),
    )
    .at(now_unix)
}

/// Records an attempt that could not even read the device.
fn failed_record(entry: &PlannedUpdate, now_unix: u64, reason: &str) -> AuditRecord {
    let package = &entry.update.instance.package;
    AuditRecord::for_package(
        format!("update-{}-{now_unix}", package.id.as_str()),
        Some(OperationKind::Update),
        package,
        Some(entry.update.available_version.as_str()),
        JobState::Failed,
        Some(&redact_path(reason)),
    )
    .at(now_unix)
}

/// Ends a pass on an audit failure, keeping what was already recorded.
fn failed_after(error: StorageError, executed: Vec<AuditRecord>, claim: PassClaim) -> PassReport {
    drop(claim);
    PassReport {
        outcome: PassOutcome::Failed(error.to_string()),
        executed,
    }
}

fn skip_record(entry: &PlannedUpdate, now_unix: u64) -> AuditRecord {
    let package = &entry.update.instance.package;
    let message = entry.decision.skip_reason().map(|reason| reason.message());
    AuditRecord::for_package(
        format!("skip-{}-{now_unix}", package.id.as_str()),
        None,
        package,
        Some(entry.update.available_version.as_str()),
        JobState::Waiting,
        message,
    )
    .at(now_unix)
}

fn dry_run_record(entry: &PlannedUpdate, now_unix: u64) -> AuditRecord {
    let package = &entry.update.instance.package;
    AuditRecord::for_package(
        format!("dry-run-{}-{now_unix}", package.id.as_str()),
        Some(OperationKind::Update),
        package,
        Some(entry.update.available_version.as_str()),
        JobState::Queued,
        Some("dry run: the provider was not asked to update"),
    )
    .at(now_unix)
}

/// Re-evaluates one planned update against the policy loaded just now.
///
/// This is the guard that makes a mid-pass policy change effective before the
/// next mutation starts; it returns `None` only when the planner produced no
/// entry, which cannot happen for a single input.
fn reevaluate(
    current_policy: &UpdatePolicy,
    entry: &plan::PlannedUpdate,
    interactions: &dyn Fn(&InstalledInstance) -> UpdateInteractions,
) -> Option<plan::PlannedUpdate> {
    plan::plan(
        std::slice::from_ref(&entry.update),
        current_policy,
        minute_of_day(),
        interactions,
    )
    .into_iter()
    .next()
}

fn load_preferences(path: &std::path::Path) -> Result<Preferences, StorageError> {
    PreferenceStore::at(path.to_path_buf()).load()
}

fn unknown_interactions(_: &InstalledInstance) -> UpdateInteractions {
    // A headless pass cannot ask anything and no provider declares what an
    // update would prompt for, so every fact stays unknown and the planner
    // skips the update instead of assuming a silent installer.
    UpdateInteractions::default()
}

fn failed(error: impl std::fmt::Display) -> PassReport {
    PassReport {
        outcome: PassOutcome::Failed(error.to_string()),
        executed: Vec::new(),
    }
}

/// Resolved host paths for one pass.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct PassPaths {
    pub preferences: PathBuf,
    pub claim: PathBuf,
    pub audit: AuditLog,
}

impl PassPaths {
    pub fn discover() -> Result<Self, StorageError> {
        let local = local_app_data().ok_or_else(|| StorageError::Corrupt {
            path: PathBuf::new(),
            reason: "no local application data directory for the maintenance runtime".to_owned(),
        })?;
        Ok(Self::under(local))
    }

    pub fn under(local_app_data: PathBuf) -> Self {
        let arca = local_app_data.join("Arca");
        Self {
            preferences: std::env::var_os("APPDATA")
                .map(PathBuf::from)
                .map(|app_data| app_data.join("Arca").join("preferences.json"))
                .unwrap_or_else(|| arca.join("preferences.json")),
            claim: arca.join("locks").join("update-pass.lock"),
            audit: AuditLog::at(arca.join("logs").join("operations.jsonl")),
        }
    }
}

fn local_app_data() -> Option<PathBuf> {
    std::env::var_os("LOCALAPPDATA")
        .map(PathBuf::from)
        .or_else(|| {
            std::env::var_os("USERPROFILE").map(|home| PathBuf::from(home).join("AppData/Local"))
        })
}

/// Local minute of day used for window decisions.
pub fn minute_of_day() -> u16 {
    #[cfg(windows)]
    {
        let mut time = WinSystemTime::default();
        // SAFETY: `GetLocalTime` writes exactly one `SYSTEMTIME` into the
        // pointer we pass, which points at a live, correctly sized struct.
        #[allow(unsafe_code)]
        unsafe {
            GetLocalTime(&raw mut time);
        }
        time.hour * 60 + time.minute
    }
    #[cfg(not(windows))]
    {
        let now = std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .map(|elapsed| elapsed.as_secs())
            .unwrap_or(0);
        ((now / 60) % (24 * 60)) as u16
    }
}

#[cfg(windows)]
#[repr(C)]
#[derive(Default)]
struct WinSystemTime {
    year: u16,
    month: u16,
    day_of_week: u16,
    day: u16,
    hour: u16,
    minute: u16,
    second: u16,
    milliseconds: u16,
}

#[cfg(windows)]
#[allow(unsafe_code)]
#[link(name = "kernel32")]
unsafe extern "system" {
    fn GetLocalTime(time: *mut WinSystemTime);
}

#[cfg(test)]
mod tests {
    use super::*;
    use arca_core::MaintenanceWindow;

    fn silent_interactions(_: &InstalledInstance) -> UpdateInteractions {
        UpdateInteractions::silent()
    }
    use std::path::PathBuf;
    use std::time::{SystemTime, UNIX_EPOCH};

    fn temp_dir(label: &str) -> PathBuf {
        let nanos = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .map(|elapsed| elapsed.as_nanos())
            .unwrap_or(0);
        let path =
            std::env::temp_dir().join(format!("arca-pass-{label}-{}-{nanos}", std::process::id()));
        std::fs::create_dir_all(&path).expect("temp dir");
        path
    }

    #[test]
    fn a_foreground_mutation_cannot_share_the_pass_claim() {
        let dir = temp_dir("foreground-claim");
        let paths = PassPaths {
            preferences: dir.join("preferences.json"),
            claim: dir.join("update-pass.lock"),
            audit: AuditLog::at(dir.join("operations.jsonl")),
        };
        let held = acquire_mutation_lock(&paths).expect("claim").expect("free");
        assert!(acquire_mutation_lock(&paths).expect("claim").is_none());
        drop(held);
        assert!(acquire_mutation_lock(&paths).expect("claim").is_some());
        let _ = std::fs::remove_dir_all(dir);
    }

    fn enabled_preferences(path: &std::path::Path) {
        let store = PreferenceStore::at(path.to_path_buf());
        let mut preferences = Preferences::default();
        if let Some(window) = MaintenanceWindow::new(0, 1_439) {
            preferences.update_policy_mut().set_window(window);
        }
        preferences.update_policy_mut().set_automatic_install(true);
        store.save(&preferences).expect("save");
    }

    /// A registered task with automatic installation off does nothing, and the
    /// log has to say so; otherwise the daily run leaves no trace at all.
    #[test]
    fn a_disabled_pass_records_why_it_did_nothing() {
        use arca_core::ProviderKind;
        use arca_core::fake::FakeProvider;

        let dir = temp_dir("disabled-pass");
        let audit = AuditLog::at(dir.join("operations.jsonl"));
        let paths = PassPaths {
            preferences: dir.join("preferences.json"),
            claim: dir.join("update-pass.lock"),
            audit: audit.clone(),
        };
        PreferenceStore::at(paths.preferences.clone())
            .save(&Preferences::default())
            .expect("save");

        let report = run_pass_with(
            FakeProvider::new(ProviderKind::Winget),
            WorkerOptions::default(),
            &paths,
        );
        assert!(matches!(report.outcome, PassOutcome::Disabled));
        let records = audit.records().expect("records");
        assert_eq!(records.len(), 1, "{records:?}");
        let record = &records[0];
        assert_eq!(record.package, "Automatic updates");
        assert_eq!(record.provider, "arca");
        assert_eq!(record.source, "scheduler");
        assert_eq!(record.state, "waiting");
        assert_eq!(
            record.message.as_deref(),
            Some("Automatic installation is off.")
        );
        let _ = std::fs::remove_dir_all(dir);
    }

    #[test]
    fn a_fake_pass_updates_observes_and_records() {
        use arca_core::fake::FakeProvider;
        use arca_core::{
            AvailableUpdate, InstallScope, InstalledInstance, Ownership, PackageId, PackageRef,
            ProviderCapabilities, ProviderKind, SourceId,
        };

        let dir = temp_dir("fake-pass");
        let paths = PassPaths {
            preferences: dir.join("preferences.json"),
            claim: dir.join("update-pass.lock"),
            audit: AuditLog::at(dir.join("operations.jsonl")),
        };
        enabled_preferences(&paths.preferences);
        let instance = InstalledInstance {
            display_name: None,
            package: PackageRef::new(
                ProviderKind::Winget,
                SourceId::new("winget").expect("source"),
                PackageId::new("Git.Git").expect("id"),
            ),
            installed_version: "1.0.0".to_owned(),
            scope: InstallScope::Unknown,
            ownership: Ownership::Observed {
                provider: ProviderKind::Winget,
            },
        };
        let mut capabilities = ProviderCapabilities::read_only();
        capabilities.update = true;
        let provider = FakeProvider::new(ProviderKind::Winget)
            .with_capabilities(capabilities)
            .with_installed(vec![instance.clone()])
            .with_updates(vec![AvailableUpdate {
                instance,
                available_version: "2.0.0".to_owned(),
            }]);
        let report = run_pass_with_interactions(
            provider.clone(),
            &silent_interactions,
            WorkerOptions::default(),
            &paths,
        );
        assert!(matches!(report.outcome, PassOutcome::Ran(_)));
        assert_eq!(report.executed.len(), 1);
        assert_eq!(provider.mutations().len(), 1);
        let recorded = paths.audit.records().expect("audit");
        // The attempt is durable before the mutation and closed after it, so a
        // crash in between still leaves a record to reconcile.
        assert_eq!(recorded.len(), 2);
        assert_eq!(recorded[0].state, "running");
        assert_eq!(recorded[1].state, "succeeded");
        assert_eq!(recorded[1].version.as_deref(), Some("2.0.0"));
        let _ = std::fs::remove_dir_all(dir);
    }

    #[test]
    fn an_interrupted_attempt_is_reconciled_from_the_device() {
        use arca_core::fake::FakeProvider;
        use arca_core::{
            InstallScope, InstalledInstance, Ownership, PackageId, PackageRef, ProviderKind,
            SourceId,
        };

        let dir = temp_dir("reconcile");
        let paths = PassPaths {
            preferences: dir.join("preferences.json"),
            claim: dir.join("update-pass.lock"),
            audit: AuditLog::at(dir.join("operations.jsonl")),
        };
        enabled_preferences(&paths.preferences);
        let package = PackageRef::new(
            ProviderKind::Winget,
            SourceId::new("winget").expect("source"),
            PackageId::new("Git.Git").expect("id"),
        );
        // A pass that died after recording the attempt and before its outcome.
        let attempt = AuditRecord::for_package(
            "update-Git.Git-1".to_owned(),
            Some(OperationKind::Update),
            &package,
            Some("2.0.0"),
            JobState::Running,
            None,
        )
        .at(1);
        paths.audit.append(&attempt).expect("record the attempt");
        let provider =
            FakeProvider::new(ProviderKind::Winget).with_installed(vec![InstalledInstance {
                display_name: None,
                package,
                installed_version: "2.0.0".to_owned(),
                scope: InstallScope::Unknown,
                ownership: Ownership::Observed {
                    provider: ProviderKind::Winget,
                },
            }]);
        let report = run_pass_with(provider.clone(), WorkerOptions::default(), &paths);
        assert!(matches!(report.outcome, PassOutcome::Ran(_)));
        assert_eq!(report.executed.len(), 1);
        assert_eq!(report.executed[0].state, "succeeded");
        assert!(
            report.executed[0]
                .message
                .as_deref()
                .unwrap_or_default()
                .contains("reconciled")
        );
        assert!(
            provider.mutations().is_empty(),
            "reconciliation never mutates"
        );
        let _ = std::fs::remove_dir_all(dir);
    }

    #[test]
    fn a_changed_installation_or_offer_is_refused_before_mutating() {
        use arca_core::fake::FakeProvider;
        use arca_core::{
            AvailableUpdate, InstallScope, InstalledInstance, Ownership, PackageId, PackageRef,
            ProviderCapabilities, ProviderKind, SourceId,
        };

        let instance = |version: &str| InstalledInstance {
            display_name: None,
            package: PackageRef::new(
                ProviderKind::Winget,
                SourceId::new("winget").expect("source"),
                PackageId::new("Git.Git").expect("id"),
            ),
            installed_version: version.to_owned(),
            scope: InstallScope::Unknown,
            ownership: Ownership::Observed {
                provider: ProviderKind::Winget,
            },
        };
        let planned = PlannedUpdate {
            update: AvailableUpdate {
                instance: instance("1.0.0"),
                available_version: "2.0.0".to_owned(),
            },
            decision: arca_core::Decision::Allowed {
                target: arca_core::UpdateTarget::of_ref(&instance("1.0.0").package),
                from: "1.0.0".to_owned(),
                to: "2.0.0".to_owned(),
            },
        };
        let mut capabilities = ProviderCapabilities::read_only();
        capabilities.update = true;

        let unchanged = FakeProvider::new(ProviderKind::Winget)
            .with_capabilities(capabilities)
            .with_updates(vec![AvailableUpdate {
                instance: instance("1.0.0"),
                available_version: "2.0.0".to_owned(),
            }]);
        assert_eq!(recheck(&unchanged, &planned), Ok(None));

        let moved = FakeProvider::new(ProviderKind::Winget)
            .with_capabilities(capabilities)
            .with_updates(vec![AvailableUpdate {
                instance: instance("1.5.0"),
                available_version: "2.0.0".to_owned(),
            }]);
        let reason = recheck(&moved, &planned).expect("read").expect("refused");
        assert!(reason.contains("installed version changed"), "{reason}");

        let gone = FakeProvider::new(ProviderKind::Winget).with_capabilities(capabilities);
        let reason = recheck(&gone, &planned).expect("read").expect("refused");
        assert!(reason.contains("no longer offered"), "{reason}");
    }

    #[test]
    fn reevaluation_applies_an_exclusion_added_after_the_plan() {
        use arca_core::{
            AvailableUpdate, Decision, InstallScope, InstalledInstance, MaintenanceWindow,
            Ownership, PackageId, PackageRef, ProviderKind, SkipReason, SourceId, UpdateTarget,
        };

        let instance = InstalledInstance {
            display_name: None,
            package: PackageRef::new(
                ProviderKind::Winget,
                SourceId::new("winget").expect("source"),
                PackageId::new("Git.Git").expect("id"),
            ),
            installed_version: "1.0.0".to_owned(),
            scope: InstallScope::User,
            ownership: Ownership::Observed {
                provider: ProviderKind::Winget,
            },
        };
        let update = AvailableUpdate {
            instance: instance.clone(),
            available_version: "2.0.0".to_owned(),
        };
        let mut policy = UpdatePolicy::default();
        policy.set_automatic_install(true);
        if let Some(window) = MaintenanceWindow::new(0, 1_439) {
            policy.set_window(window);
        }
        let planned = plan::plan(
            std::slice::from_ref(&update),
            &policy,
            600,
            &silent_interactions,
        );
        assert!(planned[0].is_allowed());

        let mut changed = policy.clone();
        assert!(changed.exclude(UpdateTarget::of(&instance)));
        let after = reevaluate(&changed, &planned[0], &silent_interactions).expect("one entry");
        assert!(matches!(
            after.decision,
            Decision::Skipped {
                reason: SkipReason::Excluded,
                ..
            }
        ));
    }

    #[test]
    fn a_failed_update_is_recorded_and_never_retried() {
        use arca_core::fake::FakeProvider;
        use arca_core::{
            AvailableUpdate, InstallScope, InstalledInstance, Ownership, PackageId, PackageRef,
            ProviderCapabilities, ProviderError, ProviderKind, SourceId,
        };

        let dir = temp_dir("failed-update");
        let paths = PassPaths {
            preferences: dir.join("preferences.json"),
            claim: dir.join("update-pass.lock"),
            audit: AuditLog::at(dir.join("operations.jsonl")),
        };
        enabled_preferences(&paths.preferences);
        let instance = InstalledInstance {
            display_name: None,
            package: PackageRef::new(
                ProviderKind::Winget,
                SourceId::new("winget").expect("source"),
                PackageId::new("Git.Git").expect("id"),
            ),
            installed_version: "1.0.0".to_owned(),
            scope: InstallScope::User,
            ownership: Ownership::Observed {
                provider: ProviderKind::Winget,
            },
        };
        let mut capabilities = ProviderCapabilities::read_only();
        capabilities.update = true;
        let provider = FakeProvider::new(ProviderKind::Winget)
            .with_capabilities(capabilities)
            .with_installed(vec![instance.clone()])
            .with_updates(vec![AvailableUpdate {
                instance,
                available_version: "2.0.0".to_owned(),
            }]);
        provider.fail_next_mutation(ProviderError::PermissionDenied {
            reason: "the manager refused the operation".to_owned(),
        });

        let report = run_pass_with_interactions(
            provider.clone(),
            &silent_interactions,
            WorkerOptions::default(),
            &paths,
        );
        assert!(matches!(report.outcome, PassOutcome::Ran(_)));

        // One attempt, recorded before and after, and the device still says
        // 1.0.0: a failed pass never claims success and never tries again.
        assert_eq!(provider.mutations().len(), 1);
        let recorded = paths.audit.records().expect("audit");
        assert_eq!(recorded.len(), 2);
        assert_eq!(recorded[0].state, "running");
        assert_eq!(recorded[1].state, "failed");
        assert!(
            recorded[1]
                .message
                .as_deref()
                .is_some_and(|message| message.contains("refused")),
            "the record must keep the manager's refusal: {:?}",
            recorded[1].message
        );
        let installed = provider.installed().expect("inventory");
        assert_eq!(
            installed
                .first()
                .map(|item| item.installed_version.as_str()),
            Some("1.0.0")
        );
        let _ = std::fs::remove_dir_all(dir);
    }

    #[test]
    fn unknown_interaction_facts_skip_without_mutating() {
        use arca_core::fake::FakeProvider;
        use arca_core::{
            AvailableUpdate, InstallScope, InstalledInstance, Ownership, PackageId, PackageRef,
            ProviderCapabilities, ProviderKind, SourceId,
        };

        let dir = temp_dir("unknown-interactions");
        let paths = PassPaths {
            preferences: dir.join("preferences.json"),
            claim: dir.join("update-pass.lock"),
            audit: AuditLog::at(dir.join("operations.jsonl")),
        };
        enabled_preferences(&paths.preferences);
        let instance = InstalledInstance {
            display_name: None,
            package: PackageRef::new(
                ProviderKind::Winget,
                SourceId::new("winget").expect("source"),
                PackageId::new("Git.Git").expect("id"),
            ),
            installed_version: "1.0.0".to_owned(),
            scope: InstallScope::User,
            ownership: Ownership::Observed {
                provider: ProviderKind::Winget,
            },
        };
        let mut capabilities = ProviderCapabilities::read_only();
        capabilities.update = true;
        let provider = FakeProvider::new(ProviderKind::Winget)
            .with_capabilities(capabilities)
            .with_installed(vec![instance.clone()])
            .with_updates(vec![AvailableUpdate {
                instance,
                available_version: "2.0.0".to_owned(),
            }]);
        let report = run_pass_with(provider.clone(), WorkerOptions::default(), &paths);
        assert!(matches!(report.outcome, PassOutcome::Ran(_)));
        assert!(provider.mutations().is_empty());
        let recorded = paths.audit.records().expect("audit");
        assert_eq!(recorded.len(), 1);
        assert_eq!(recorded[0].state, "waiting");
        assert_eq!(
            recorded[0].message.as_deref(),
            Some("Arca cannot tell whether this update needs a prompt.")
        );
        let _ = std::fs::remove_dir_all(dir);
    }

    #[test]
    fn a_pass_without_preferences_is_disabled() {
        let dir = temp_dir("disabled");
        let paths = PassPaths {
            preferences: dir.join("preferences.json"),
            claim: dir.join("locks/update-pass.lock"),
            audit: AuditLog::at(dir.join("logs/operations.jsonl")),
        };
        let report = run_pass_at(WorkerOptions::default(), &paths);
        assert_eq!(report.outcome, PassOutcome::Disabled);
        assert!(report.executed.is_empty());
        let _ = std::fs::remove_dir_all(dir);
    }

    #[test]
    fn a_second_pass_while_claimed_reports_already_running() {
        let dir = temp_dir("claimed");
        let paths = PassPaths {
            preferences: dir.join("preferences.json"),
            claim: dir.join("locks/update-pass.lock"),
            audit: AuditLog::at(dir.join("logs/operations.jsonl")),
        };
        let held = PassClaim::acquire(&paths.claim, claim::now_unix())
            .expect("acquire")
            .expect("claim");
        let report = run_pass_at(WorkerOptions::default(), &paths);
        assert_eq!(report.outcome, PassOutcome::AlreadyRunning);
        held.release().expect("release");
        let _ = std::fs::remove_dir_all(dir);
    }
}
