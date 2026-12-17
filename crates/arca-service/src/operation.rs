use arca_core::{
    Consent, InstalledInstance, JobState, OperationKind, OperationRequest, PackageProvider,
    PackageRef, ProviderError, ProviderKind,
};

/// Typed service failures. A provider failure during execution is reported as
/// a failed job outcome; these errors mean the request never ran.
#[derive(Clone, Debug, PartialEq, Eq, thiserror::Error)]
pub enum ServiceError {
    #[error("consent does not cover this exact request")]
    ConsentRequired,
    #[error("provider does not support {operation}")]
    Unsupported { operation: &'static str },
    #[error("invalid request: {reason}")]
    InvalidRequest { reason: String },
    #[error(transparent)]
    Provider(#[from] ProviderError),
}

/// The settled result of one operation, reconciled against observed state.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct JobOutcome {
    pub request: OperationRequest,
    pub state: JobState,
    pub observed: Option<InstalledInstance>,
    pub message: Option<String>,
}

impl JobOutcome {
    pub fn succeeded(&self) -> bool {
        self.state == JobState::Succeeded
    }
}

#[derive(Debug)]
pub struct OperationService<P> {
    provider: P,
}

impl<P: PackageProvider> OperationService<P> {
    pub fn new(provider: P) -> Self {
        Self { provider }
    }

    pub fn provider(&self) -> &P {
        &self.provider
    }

    /// Validates consent and capability, performs exactly one mutation, then
    /// reconciles against observed installed state. The provider call blocks;
    /// callers run this off the UI thread.
    pub fn execute(
        &self,
        request: &OperationRequest,
        consent: &Consent,
    ) -> Result<JobOutcome, ServiceError> {
        let capabilities = self.provider.capabilities();
        let supported = match request.kind {
            OperationKind::Install => capabilities.install,
            OperationKind::Update => capabilities.update,
            OperationKind::Uninstall => capabilities.uninstall,
        };
        if !supported {
            return Err(ServiceError::Unsupported {
                operation: request.kind.as_str(),
            });
        }
        if request.target.provider != self.provider.kind() {
            return Err(ServiceError::InvalidRequest {
                reason: format!(
                    "target provider {} does not match service provider {}",
                    request.target.provider.as_str(),
                    self.provider.kind().as_str()
                ),
            });
        }
        if !consent.covers(request) {
            return Err(ServiceError::ConsentRequired);
        }

        // A source that cannot list installations (the Microsoft Store) cannot
        // say what is installed before or after a mutation. Skipping observation
        // lets the documented install still run; the outcome is then reported as
        // unverified instead of failed or silently claimed as success.
        let observable = capabilities.list_installed;
        let before = if observable {
            self.find(&request.target)?
        } else {
            None
        };
        let outcome = match request.kind {
            // The scope the user consented to is part of the request: a machine
            // install must not silently become a user install, or the reverse.
            OperationKind::Install => {
                self.provider
                    .install(&request.target, request.version.as_deref(), request.scope)
            }
            OperationKind::Update => {
                self.provider
                    .update(&request.target, request.version.as_deref(), request.scope)
            }
            OperationKind::Uninstall => self.provider.uninstall(&request.target, request.scope),
        };

        let (state, message, observed) = match outcome {
            Ok(()) if !observable => (
                JobState::Unverified,
                Some(format!(
                    "{} reported success, but this source cannot report installed state, so the result was not verified",
                    manager_label(self.provider.kind())
                )),
                None,
            ),
            Ok(()) => match self.provider.installed() {
                Ok(instances) => {
                    let after = instances
                        .into_iter()
                        .find(|instance| same_identity(&instance.package, &request.target));
                    match reconcile(request, before.as_ref(), after.as_ref()) {
                        Ok(message) => (JobState::Succeeded, message, after),
                        Err(reason) => (JobState::Failed, Some(reason), after),
                    }
                }
                Err(error) => (
                    JobState::Failed,
                    Some(format!(
                        "the operation ran, but installed state could not be verified: {error}"
                    )),
                    None,
                ),
            },
            Err(ProviderError::Canceled) => (
                JobState::Canceled,
                Some("the operation was canceled".to_owned()),
                if observable {
                    self.observe(&request.target)
                } else {
                    None
                },
            ),
            Err(error) => (
                JobState::Failed,
                Some(error.to_string()),
                if observable {
                    self.observe(&request.target)
                } else {
                    None
                },
            ),
        };

        Ok(JobOutcome {
            request: request.clone(),
            state,
            observed,
            message,
        })
    }

    /// The single installed instance for `target`, or an error when the source
    /// reports more than one: the same package can be installed per user and
    /// per machine, and mutating one of them without being told which is not a
    /// choice the engine may make.
    fn find(&self, target: &PackageRef) -> Result<Option<InstalledInstance>, ProviderError> {
        Self::single(self.provider.installed()?, target)
    }

    fn observe(&self, target: &PackageRef) -> Option<InstalledInstance> {
        self.provider
            .installed()
            .ok()
            .and_then(|instances| Self::single(instances, target).ok().flatten())
    }

    fn single(
        instances: Vec<InstalledInstance>,
        target: &PackageRef,
    ) -> Result<Option<InstalledInstance>, ProviderError> {
        let mut matches: Vec<InstalledInstance> = instances
            .into_iter()
            .filter(|instance| same_identity(&instance.package, target))
            .collect();
        match matches.len() {
            0 => Ok(None),
            1 => Ok(matches.pop()),
            candidates => Err(ProviderError::Ambiguous { candidates }),
        }
    }
}

/// The manager named in the outcome of a source that cannot report inventory.
fn manager_label(kind: ProviderKind) -> &'static str {
    match kind {
        ProviderKind::Winget => "WinGet",
        ProviderKind::MsStore => "The Microsoft Store",
        ProviderKind::Scoop => "Scoop",
    }
}

/// Whether two references name the same installation.
///
/// Scope is deliberately not part of this predicate: no installed provider
/// reports a scope, so adding it here would reject every instance instead of
/// disambiguating one. Ambiguity is handled by [`OperationServiceImpl::single`].
fn same_identity(candidate: &PackageRef, requested: &PackageRef) -> bool {
    candidate.provider == requested.provider
        && candidate.source == requested.source
        && candidate.id == requested.id
}

fn reconcile(
    request: &OperationRequest,
    before: Option<&InstalledInstance>,
    after: Option<&InstalledInstance>,
) -> Result<Option<String>, String> {
    match request.kind {
        OperationKind::Install => {
            let Some(after) = after else {
                return Err("no installed instance was observed after install".to_owned());
            };
            if let Some(expected) = &request.version
                && &after.installed_version != expected
            {
                return Err(format!(
                    "observed version {} does not match the requested version {expected}",
                    after.installed_version
                ));
            }
            Ok(Some(format!(
                "installed version {}",
                after.installed_version
            )))
        }
        OperationKind::Update => {
            let Some(before) = before else {
                return Err("no installed instance matched the update target".to_owned());
            };
            let Some(after) = after else {
                return Err("the update target is no longer observed as installed".to_owned());
            };
            if let Some(expected) = &request.version
                && &after.installed_version != expected
            {
                return Err(format!(
                    "observed version {} does not match the requested version {expected}",
                    after.installed_version
                ));
            }
            // A pinned target makes the expected version known, but it does not
            // make "installed the version it already had" a successful update.
            if before.installed_version == after.installed_version {
                return Err(format!(
                    "installed version did not change ({})",
                    after.installed_version
                ));
            }
            Ok(Some(format!(
                "updated from {} to {}",
                before.installed_version, after.installed_version
            )))
        }
        OperationKind::Uninstall => match after {
            Some(after) => Err(format!(
                "an installed instance is still observed ({})",
                after.installed_version
            )),
            None => Ok(Some("no installed instance remains".to_owned())),
        },
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use arca_core::fake::FakeProvider;
    use arca_core::{
        InstallScope, Ownership, PackageId, ProviderCapabilities, ProviderKind, SourceId,
    };

    fn mutable_capabilities() -> ProviderCapabilities {
        ProviderCapabilities {
            install: true,
            update: true,
            uninstall: true,
            ..ProviderCapabilities::read_only()
        }
    }

    fn provider() -> FakeProvider {
        FakeProvider::new(ProviderKind::Winget).with_capabilities(mutable_capabilities())
    }

    fn git() -> PackageRef {
        PackageRef::new(
            ProviderKind::Winget,
            SourceId::new("winget").unwrap(),
            PackageId::new("Git.Git").unwrap(),
        )
    }

    fn make_request(kind: OperationKind, version: Option<&str>) -> OperationRequest {
        OperationRequest {
            kind,
            target: git(),
            version: version.map(str::to_owned),
            scope: InstallScope::Unknown,
        }
    }

    fn installed(version: &str) -> InstalledInstance {
        InstalledInstance {
            display_name: None,
            package: git(),
            installed_version: version.to_owned(),
            scope: InstallScope::Machine,
            ownership: Ownership::Observed {
                provider: ProviderKind::Winget,
            },
        }
    }

    #[test]
    fn two_installations_of_one_package_are_never_guessed_between() {
        // A per-user and a per-machine installation share the exact identity
        // the provider reports; mutating one of them silently would change a
        // scope the user never chose.
        let first = installed("1.0.0");
        let mut second = installed("2.0.0");
        second.scope = InstallScope::User;
        let provider = provider().with_installed(vec![first, second]);
        let service = OperationService::new(provider.clone());
        let request = make_request(OperationKind::Uninstall, None);
        let consent = Consent::grant(&request);

        assert_eq!(
            service.execute(&request, &consent).unwrap_err(),
            ServiceError::Provider(ProviderError::Ambiguous { candidates: 2 })
        );
        assert!(provider.mutations().is_empty());
    }

    #[test]
    fn consent_must_cover_the_exact_request() {
        let service = OperationService::new(provider());
        let request = make_request(OperationKind::Install, Some("2.56.1.2"));
        let consent = Consent::grant(&make_request(OperationKind::Install, None));

        assert_eq!(
            service.execute(&request, &consent).unwrap_err(),
            ServiceError::ConsentRequired
        );
    }

    #[test]
    fn unsupported_mutations_never_reach_the_provider() {
        let plain = FakeProvider::new(ProviderKind::Winget);
        let service = OperationService::new(plain);
        let request = make_request(OperationKind::Install, None);
        let consent = Consent::grant(&request);

        assert_eq!(
            service.execute(&request, &consent).unwrap_err(),
            ServiceError::Unsupported {
                operation: "install"
            }
        );
    }

    #[test]
    fn a_request_for_another_provider_is_rejected() {
        let service = OperationService::new(provider());
        let request = OperationRequest {
            target: PackageRef::new(
                ProviderKind::Scoop,
                SourceId::new("main").unwrap(),
                PackageId::new("git").unwrap(),
            ),
            ..make_request(OperationKind::Install, None)
        };
        let consent = Consent::grant(&request);

        assert!(matches!(
            service.execute(&request, &consent).unwrap_err(),
            ServiceError::InvalidRequest { .. }
        ));
    }

    #[test]
    fn the_consented_scope_reaches_the_provider() {
        let service = OperationService::new(provider());
        let request = OperationRequest {
            scope: InstallScope::Machine,
            ..make_request(OperationKind::Install, Some("2.56.1.2"))
        };
        let consent = Consent::grant(&request);

        service.execute(&request, &consent).unwrap();

        let mutations = service.provider().mutations();
        assert_eq!(mutations.len(), 1);
        assert_eq!(
            mutations[0].scope,
            InstallScope::Machine,
            "a consented scope must not be dropped between the dialog and the manager"
        );
    }

    #[test]
    fn install_succeeds_only_when_an_instance_is_observed() {
        let service = OperationService::new(provider());
        let request = make_request(OperationKind::Install, Some("2.56.1.2"));
        let consent = Consent::grant(&request);

        let outcome = service.execute(&request, &consent).unwrap();
        assert!(outcome.succeeded());
        assert_eq!(
            outcome.observed.as_ref().unwrap().installed_version,
            "2.56.1.2"
        );
        assert_eq!(service.provider().mutations().len(), 1);
    }

    #[test]
    fn update_reports_the_observed_version_change() {
        let service = OperationService::new(provider().with_installed(vec![installed("1.0.0")]));
        let request = make_request(OperationKind::Update, Some("2.0.0"));
        let consent = Consent::grant(&request);

        let outcome = service.execute(&request, &consent).unwrap();
        assert!(outcome.succeeded());
        assert_eq!(
            outcome.observed.as_ref().unwrap().installed_version,
            "2.0.0"
        );
        assert_eq!(
            outcome.message.as_deref(),
            Some("updated from 1.0.0 to 2.0.0")
        );
    }

    #[test]
    fn an_update_that_changes_nothing_is_not_a_success() {
        let service = OperationService::new(provider().with_installed(vec![installed("2.0.0")]));
        let request = make_request(OperationKind::Update, None);
        let consent = Consent::grant(&request);

        let outcome = service.execute(&request, &consent).unwrap();
        assert_eq!(outcome.state, JobState::Failed);
        assert!(
            outcome
                .message
                .as_deref()
                .unwrap_or_default()
                .contains("did not change")
        );
    }

    #[test]
    fn update_without_an_installed_instance_fails() {
        let service = OperationService::new(provider());
        let request = make_request(OperationKind::Update, Some("2.0.0"));
        let consent = Consent::grant(&request);

        let outcome = service.execute(&request, &consent).unwrap();
        assert_eq!(outcome.state, JobState::Failed);
    }

    #[test]
    fn uninstall_succeeds_only_when_no_instance_remains() {
        let service = OperationService::new(provider().with_installed(vec![installed("2.0.0")]));
        let request = make_request(OperationKind::Uninstall, None);
        let consent = Consent::grant(&request);

        let outcome = service.execute(&request, &consent).unwrap();
        assert!(outcome.succeeded());
        assert!(outcome.observed.is_none());
    }

    #[test]
    fn canceled_provider_calls_settle_as_canceled() {
        let service = OperationService::new(provider());
        service
            .provider()
            .fail_next_mutation(ProviderError::Canceled);
        let request = make_request(OperationKind::Install, None);
        let consent = Consent::grant(&request);

        let outcome = service.execute(&request, &consent).unwrap();
        assert_eq!(outcome.state, JobState::Canceled);
    }

    #[test]
    fn a_source_without_inventory_gets_an_unverified_outcome_after_success() {
        let capabilities = ProviderCapabilities {
            install: true,
            list_installed: false,
            ..ProviderCapabilities::read_only()
        };
        let provider = FakeProvider::new(ProviderKind::MsStore).with_capabilities(capabilities);
        let service = OperationService::new(provider);
        let request = OperationRequest {
            kind: OperationKind::Install,
            target: PackageRef::new(
                ProviderKind::MsStore,
                SourceId::new("msstore").unwrap(),
                PackageId::new("9NKSQGP7F2NH").unwrap(),
            ),
            version: None,
            scope: InstallScope::Unknown,
        };
        let consent = Consent::grant(&request);

        let outcome = service.execute(&request, &consent).unwrap();
        assert_eq!(outcome.state, JobState::Unverified);
        assert!(!outcome.succeeded());
        assert!(outcome.observed.is_none());
        let message = outcome.message.unwrap_or_default();
        assert!(message.contains("reported success"), "{message}");
        assert!(message.contains("not verified"), "{message}");
        assert_eq!(service.provider().mutations().len(), 1);
    }

    #[test]
    fn provider_failures_settle_as_failed_jobs() {
        let service = OperationService::new(provider());
        service
            .provider()
            .fail_next_mutation(ProviderError::PermissionDenied {
                reason: "elevation declined".to_owned(),
            });
        let request = make_request(OperationKind::Install, None);
        let consent = Consent::grant(&request);

        let outcome = service.execute(&request, &consent).unwrap();
        assert_eq!(outcome.state, JobState::Failed);
        assert!(
            outcome
                .message
                .as_deref()
                .unwrap_or_default()
                .contains("permission denied")
        );
    }
}
