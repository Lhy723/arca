use crate::package::{InstallScope, PackageRef};

/// The mutation a request asks a provider to perform.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum OperationKind {
    Install,
    Update,
    Uninstall,
}

impl OperationKind {
    pub const fn as_str(self) -> &'static str {
        match self {
            Self::Install => "install",
            Self::Update => "update",
            Self::Uninstall => "uninstall",
        }
    }
}

/// Observable job state. Terminal states never transition again.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum JobState {
    Queued,
    /// Blocked on something outside the job (consent, elevation, user input).
    Waiting,
    Running,
    Succeeded,
    Failed,
    Canceled,
    /// The manager reported success, but the source cannot report installed
    /// state, so Arca could not reconcile the outcome against observation.
    Unverified,
}

impl JobState {
    /// Stable lowercase name used in diagnostics and user-facing state lines.
    pub fn as_str(self) -> &'static str {
        match self {
            Self::Queued => "queued",
            Self::Waiting => "waiting",
            Self::Running => "running",
            Self::Succeeded => "succeeded",
            Self::Failed => "failed",
            Self::Canceled => "canceled",
            Self::Unverified => "unverified",
        }
    }

    pub fn is_terminal(self) -> bool {
        matches!(
            self,
            Self::Succeeded | Self::Failed | Self::Canceled | Self::Unverified
        )
    }

    pub fn can_transition_to(self, next: Self) -> bool {
        match self {
            Self::Queued | Self::Waiting => {
                matches!(next, Self::Running | Self::Canceled | Self::Failed)
            }
            Self::Running => matches!(
                next,
                Self::Succeeded | Self::Failed | Self::Canceled | Self::Unverified
            ),
            Self::Succeeded | Self::Failed | Self::Canceled | Self::Unverified => false,
        }
    }
}

/// An explicit operation request. The exact target identity is mandatory.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct OperationRequest {
    pub kind: OperationKind,
    pub target: PackageRef,
    pub version: Option<String>,
    pub scope: InstallScope,
}

/// Consent for one concrete request.
///
/// The UI constructs this only after showing the exact source, package
/// identity and version and receiving an explicit confirmation. It is a
/// record of that decision, not a permission boundary; the service still
/// revalidates the request and provider capability before executing.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Consent {
    request: OperationRequest,
}

impl Consent {
    pub fn grant(request: &OperationRequest) -> Self {
        Self {
            request: request.clone(),
        }
    }

    pub fn covers(&self, request: &OperationRequest) -> bool {
        self.request == *request
    }

    pub fn request(&self) -> &OperationRequest {
        &self.request
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::package::{PackageId, ProviderKind, SourceId};

    #[test]
    fn running_jobs_settle_once_into_a_terminal_state() {
        assert!(JobState::Queued.can_transition_to(JobState::Running));
        assert!(JobState::Waiting.can_transition_to(JobState::Running));
        assert!(JobState::Running.can_transition_to(JobState::Succeeded));
        assert!(JobState::Running.can_transition_to(JobState::Canceled));
        assert!(!JobState::Running.can_transition_to(JobState::Queued));
        assert!(!JobState::Succeeded.can_transition_to(JobState::Running));
        assert!(!JobState::Failed.can_transition_to(JobState::Canceled));
        // A result Arca could not verify is settled, but never becomes a success.
        assert!(JobState::Running.can_transition_to(JobState::Unverified));
        assert!(JobState::Unverified.is_terminal());
        assert!(!JobState::Unverified.can_transition_to(JobState::Succeeded));
    }

    #[test]
    fn queued_jobs_may_fail_or_cancel_before_running() {
        assert!(JobState::Queued.can_transition_to(JobState::Failed));
        assert!(JobState::Queued.can_transition_to(JobState::Canceled));
        assert!(!JobState::Waiting.can_transition_to(JobState::Succeeded));
        assert!(JobState::Succeeded.is_terminal());
        assert!(!JobState::Running.is_terminal());
    }

    #[test]
    fn requests_carry_the_exact_target() {
        let request = OperationRequest {
            kind: OperationKind::Install,
            target: PackageRef::new(
                ProviderKind::Winget,
                SourceId::new("winget").unwrap(),
                PackageId::new("Git.Git").unwrap(),
            ),
            version: Some("2.56.1.2".to_owned()),
            scope: InstallScope::User,
        };
        assert_eq!(request.target.id.as_str(), "Git.Git");
        assert_eq!(request.kind.as_str(), "install");
    }
}
