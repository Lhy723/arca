use std::fmt;
use std::str::FromStr;

/// Maximum accepted length for a package or source identifier.
const MAX_IDENTIFIER_LEN: usize = 256;

/// Rejections for package/source identities and catalog grouping.
#[derive(Clone, Debug, PartialEq, Eq, thiserror::Error)]
pub enum IdentityError {
    #[error("identifier must not be empty")]
    Empty,
    #[error("identifier must not contain whitespace, control or invisible formatting characters")]
    InvalidCharacters,
    #[error("identifier must be at most {MAX_IDENTIFIER_LEN} bytes")]
    TooLong,
    #[error("a catalog application needs at least one package reference")]
    NoCandidates,
}

/// Characters in the Unicode `Cf` (format) category, which `is_control` does
/// not cover.
///
/// A provider id is shown to the user in the consent card and then passed as an
/// argument byte for byte, so an id carrying, say, U+202E would render in one
/// order and install in another. Nothing legitimate needs them in an id, so the
/// gate refuses them instead of trying to escape them at every render site.
fn is_invisible_format(ch: char) -> bool {
    matches!(ch,
        '\u{00AD}' | '\u{0600}'..='\u{0605}' | '\u{061C}' | '\u{06DD}' | '\u{070F}'
        | '\u{0890}'..='\u{0891}' | '\u{08E2}' | '\u{180E}'
        | '\u{200B}'..='\u{200F}' | '\u{202A}'..='\u{202E}'
        | '\u{2060}'..='\u{2064}' | '\u{2066}'..='\u{206F}'
        | '\u{FEFF}' | '\u{FFF9}'..='\u{FFFB}'
        | '\u{1BCA0}'..='\u{1BCA3}' | '\u{1D173}'..='\u{1D17A}'
        | '\u{E0001}' | '\u{E0020}'..='\u{E007F}')
}

fn validate_identifier(raw: String) -> Result<String, IdentityError> {
    if raw.is_empty() {
        return Err(IdentityError::Empty);
    }
    if raw.len() > MAX_IDENTIFIER_LEN {
        return Err(IdentityError::TooLong);
    }
    if raw
        .chars()
        .any(|ch| ch.is_whitespace() || ch.is_control() || is_invisible_format(ch))
    {
        return Err(IdentityError::InvalidCharacters);
    }
    Ok(raw)
}

/// The package manager family a reference belongs to.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub enum ProviderKind {
    Winget,
    Scoop,
    MsStore,
}

impl ProviderKind {
    pub const fn as_str(self) -> &'static str {
        match self {
            Self::Winget => "winget",
            Self::Scoop => "scoop",
            Self::MsStore => "msstore",
        }
    }
}

impl fmt::Display for ProviderKind {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(self.as_str())
    }
}

/// A native package identifier as published by its source.
#[derive(Clone, Debug, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub struct PackageId(String);

impl PackageId {
    pub fn new(raw: impl Into<String>) -> Result<Self, IdentityError> {
        validate_identifier(raw.into()).map(Self)
    }

    pub fn as_str(&self) -> &str {
        &self.0
    }
}

impl fmt::Display for PackageId {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(&self.0)
    }
}

impl FromStr for PackageId {
    type Err = IdentityError;

    fn from_str(raw: &str) -> Result<Self, Self::Err> {
        Self::new(raw)
    }
}

/// A source or bucket identity as named by its provider.
#[derive(Clone, Debug, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub struct SourceId(String);

impl SourceId {
    pub fn new(raw: impl Into<String>) -> Result<Self, IdentityError> {
        validate_identifier(raw.into()).map(Self)
    }

    pub fn as_str(&self) -> &str {
        &self.0
    }
}

impl fmt::Display for SourceId {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(&self.0)
    }
}

impl FromStr for SourceId {
    type Err = IdentityError;

    fn from_str(raw: &str) -> Result<Self, Self::Err> {
        Self::new(raw)
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Architecture {
    X64,
    X86,
    Arm64,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum InstallScope {
    User,
    Machine,
    Unknown,
}

/// Which manager is believed to own an observed installation.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Ownership {
    Observed { provider: ProviderKind },
    Unknown,
}

/// One observed installation with a provider-reported newer version.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct AvailableUpdate {
    pub instance: InstalledInstance,
    pub available_version: String,
}

/// Exact, source-qualified package identity.
///
/// A display name is never a package identity; grouping lives in [`CatalogApp`].
#[derive(Clone, Debug, PartialEq, Eq, Hash)]
pub struct PackageRef {
    pub provider: ProviderKind,
    pub source: SourceId,
    pub id: PackageId,
    pub architecture: Option<Architecture>,
    pub scope: Option<InstallScope>,
}

impl PackageRef {
    pub fn new(provider: ProviderKind, source: SourceId, id: PackageId) -> Self {
        Self {
            provider,
            source,
            id,
            architecture: None,
            scope: None,
        }
    }
}

/// A canonical display identity with one or more source-qualified candidates.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct CatalogApp {
    display_name: String,
    summary: Option<String>,
    version: Option<String>,
    refs: Vec<PackageRef>,
}

impl CatalogApp {
    pub fn new(
        display_name: impl Into<String>,
        refs: Vec<PackageRef>,
    ) -> Result<Self, IdentityError> {
        if refs.is_empty() {
            return Err(IdentityError::NoCandidates);
        }
        Ok(Self {
            display_name: display_name.into(),
            summary: None,
            version: None,
            refs,
        })
    }

    pub fn display_name(&self) -> &str {
        &self.display_name
    }

    pub fn summary(&self) -> Option<&str> {
        self.summary.as_deref()
    }

    pub fn with_summary(mut self, summary: impl Into<String>) -> Self {
        self.summary = Some(summary.into());
        self
    }

    /// The version this source currently offers, when the source reports one.
    pub fn version(&self) -> Option<&str> {
        self.version.as_deref()
    }

    pub fn with_version(mut self, version: impl Into<String>) -> Self {
        self.version = Some(version.into());
        self
    }

    pub fn refs(&self) -> &[PackageRef] {
        &self.refs
    }

    pub fn with_display_name(mut self, display_name: impl Into<String>) -> Self {
        self.display_name = display_name.into();
        self
    }

    pub fn push_ref(&mut self, package: PackageRef) {
        self.refs.push(package);
    }
}

/// Source-provided details for one exact package reference.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct CatalogDetails {
    pub package: PackageRef,
    pub name: String,
    pub version: Option<String>,
    pub publisher: Option<String>,
    pub description: Option<String>,
    pub homepage: Option<String>,
    pub license: Option<String>,
    pub installer_sha256: Option<String>,
    /// Microsoft Store product id when the source reports one; used only to
    /// open the official Store page, never as an install route.
    pub store_product_id: Option<String>,
    /// Pricing text the source reports (the Store's "Free"), never computed.
    pub pricing: Option<String>,
    /// Category the source assigns to the package, when it reports one.
    pub category: Option<String>,
    /// The source's terms-of-transaction URL, shown before a Store consent.
    pub terms_url: Option<String>,
}

/// An observed installation. Unknown ownership is a valid state.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct InstalledInstance {
    pub package: PackageRef,
    /// The name the package manager reports for this installation, when it reports one.
    ///
    /// It is metadata the source observed, not an identity: matching, ownership and routing
    /// keep using [`PackageRef`]. Rows that name nothing keep `None` and show their id.
    pub display_name: Option<String>,
    pub installed_version: String,
    pub scope: InstallScope,
    pub ownership: Ownership,
}

impl InstalledInstance {
    /// The name to show for this installation: the reported display name, or the package id.
    pub fn label(&self) -> &str {
        match self.display_name.as_deref() {
            Some(name) if !name.trim().is_empty() => name,
            _ => self.package.id.as_str(),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn package_ref() -> PackageRef {
        PackageRef::new(
            ProviderKind::Winget,
            SourceId::new("winget").unwrap(),
            PackageId::new("Git.Git").unwrap(),
        )
    }

    #[test]
    fn identifiers_reject_invisible_formatting_characters() {
        // A right-to-left override would render "moc.elgoog<E2><80><AE>" as a
        // different, plausible package while the bytes executed stay the same.
        assert_eq!(
            PackageId::new("moc.elgoog\u{202E}"),
            Err(IdentityError::InvalidCharacters)
        );
        assert_eq!(
            SourceId::new("wing\u{200B}et"),
            Err(IdentityError::InvalidCharacters)
        );
        assert_eq!(
            PackageId::new("Git\u{FEFF}.Git"),
            Err(IdentityError::InvalidCharacters)
        );
        // Ordinary non-ASCII text is not a formatting character and stays legal.
        assert!(PackageId::new("Git.配置").is_ok());
    }

    #[test]
    fn package_ids_reject_empty_and_malformed_values() {
        assert_eq!(PackageId::new(""), Err(IdentityError::Empty));
        assert_eq!(
            PackageId::new("Git Git"),
            Err(IdentityError::InvalidCharacters)
        );
        assert_eq!(
            PackageId::new("Git\nGit"),
            Err(IdentityError::InvalidCharacters)
        );
        assert_eq!(
            PackageId::new("x".repeat(MAX_IDENTIFIER_LEN + 1)),
            Err(IdentityError::TooLong)
        );
        assert!(PackageId::new("7zip.7zip").is_ok());
    }

    #[test]
    fn identity_is_qualified_by_provider_and_source_not_name() {
        let winget = package_ref();
        let scoop = PackageRef {
            provider: ProviderKind::Scoop,
            source: SourceId::new("main").unwrap(),
            id: PackageId::new("Git.Git").unwrap(),
            architecture: None,
            scope: None,
        };
        assert_ne!(winget, scoop);
        assert_eq!(winget.id, scoop.id);

        let other_source = PackageRef {
            source: SourceId::new("winget-font").unwrap(),
            ..winget.clone()
        };
        assert_ne!(winget, other_source);
    }

    #[test]
    fn catalog_app_requires_at_least_one_candidate() {
        assert_eq!(
            CatalogApp::new("Git", Vec::new()),
            Err(IdentityError::NoCandidates)
        );
        let app = CatalogApp::new("Git", vec![package_ref()]).unwrap();
        assert_eq!(app.refs().len(), 1);
        assert_eq!(app.display_name(), "Git");
        assert!(app.summary().is_none());
        assert!(app.version().is_none());
    }

    #[test]
    fn catalog_app_carries_a_source_reported_version_hint() {
        let app = CatalogApp::new("Git", vec![package_ref()])
            .unwrap()
            .with_version("2.56.1.2");
        assert_eq!(app.version(), Some("2.56.1.2"));
    }
}
