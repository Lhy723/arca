//! Versioned community mapping registry.
//!
//! A mapping links exact source-qualified package identities so catalog
//! offerings from different sources can be presented as one app. Display
//! names are never grouping evidence. The bundled registry is compiled into
//! the crate from `data/community-mappings.json`; user-defined local groups
//! passed to [`CommunityMappings::apply`] take precedence over bundled groups
//! for any colliding member. Mappings only affect catalog grouping and never
//! imply ownership, trust, or permission.

use std::collections::HashMap;
use std::sync::LazyLock;

use crate::package::{PackageId, PackageRef, ProviderKind, SourceId};

/// The bundled community mapping data format version this build understands.
pub const COMMUNITY_MAPPINGS_VERSION: u32 = 1;

const BUNDLED_JSON: &str = include_str!("../../../data/community-mappings.json");

/// One labelled group of exact source-qualified package identities.
///
/// Groups are short editorial labels (for example `Git` or `7-Zip`) plus the
/// provenance of the mapping and at least two distinct members. Local groups
/// built by users use the same shape and are validated by [`MappingGroup::new`].
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct MappingGroup {
    /// Editorial display label for the group, never used as grouping evidence.
    pub label: String,
    /// Where the mapping came from, for example `maintainer-curated`.
    pub provenance: String,
    /// Exact source-qualified identities belonging to this group.
    pub members: Vec<PackageRef>,
}

impl MappingGroup {
    /// Builds and validates a mapping group.
    ///
    /// Rejects an empty label or provenance, fewer than two members, and a
    /// member listed more than once within the same group.
    pub fn new(
        label: impl Into<String>,
        provenance: impl Into<String>,
        members: Vec<PackageRef>,
    ) -> Result<Self, MappingError> {
        let group = Self {
            label: label.into(),
            provenance: provenance.into(),
            members,
        };
        let mut owners = HashMap::new();
        validate_group(&group, &mut owners)?;
        Ok(group)
    }
}

/// A validation or parsing failure for community mappings.
#[derive(Clone, Debug, PartialEq, Eq, thiserror::Error)]
pub enum MappingError {
    /// The file declares a format version this build cannot read.
    #[error("community mappings use unsupported version {found} (this build reads {supported})")]
    UnsupportedVersion { found: u32, supported: u32 },
    /// The JSON document is malformed or does not match the schema.
    #[error("community mappings are not valid JSON: {reason}")]
    InvalidJson { reason: String },
    /// A group has no usable label, provenance, or shape.
    #[error("mapping group is invalid: {reason}")]
    InvalidGroup { reason: String },
    /// A group names an empty, oversized, or whitespace-containing package id.
    #[error("mapping group '{label}' has an invalid member id '{id}': {reason}")]
    InvalidMember {
        label: String,
        id: String,
        reason: String,
    },
    /// A group names a provider string that is not a supported source family.
    #[error("mapping group '{label}' has an invalid provider '{provider}'")]
    BadProvider { label: String, provider: String },
    /// A group names a source string that is not a valid source identity.
    #[error("mapping group '{label}' has an invalid source '{source_id}': {reason}")]
    BadSource {
        label: String,
        source_id: String,
        reason: String,
    },
    /// A group must link at least two members to group anything.
    #[error("mapping group '{label}' has fewer than 2 members")]
    TooFewMembers { label: String },
    /// A source-qualified member is claimed by more than one group.
    #[error(
        "package {provider}:{source_id}:{id} is mapped by more than one group ('{first_label}' and '{second_label}')"
    )]
    DuplicateMember {
        provider: ProviderKind,
        source_id: String,
        id: String,
        first_label: String,
        second_label: String,
    },
}

/// A validated, versioned set of mapping groups.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct CommunityMappings {
    version: u32,
    mappings: Vec<MappingGroup>,
}

impl CommunityMappings {
    /// Creates a registry, validating the version and every group.
    ///
    /// Rejects unsupported versions, malformed groups, groups with fewer than
    /// two members, and any member claimed by more than one group.
    pub fn new(version: u32, mappings: Vec<MappingGroup>) -> Result<Self, MappingError> {
        if version != COMMUNITY_MAPPINGS_VERSION {
            return Err(MappingError::UnsupportedVersion {
                found: version,
                supported: COMMUNITY_MAPPINGS_VERSION,
            });
        }
        if mappings.len() > MAX_GROUPS {
            return Err(MappingError::InvalidGroup {
                reason: format!("registry declares more than {MAX_GROUPS} groups"),
            });
        }
        let mut owners = HashMap::new();
        for group in &mappings {
            validate_group(group, &mut owners)?;
        }
        Ok(Self { version, mappings })
    }

    /// The format version of this registry.
    pub fn version(&self) -> u32 {
        self.version
    }

    /// The groups in declaration order.
    pub fn mappings(&self) -> &[MappingGroup] {
        &self.mappings
    }

    /// Parses a mapping document (the bundled shape) from JSON text.
    ///
    /// The same validation as [`CommunityMappings::new`] applies, so user
    /// files are rejected exactly like bundled data when malformed.
    pub fn from_json(text: &str) -> Result<Self, MappingError> {
        parse_mappings(text)
    }

    /// Loads the bundled registry, parsing the compiled-in file once.
    ///
    /// The parsed result is cached in a [`LazyLock`]; every call returns a
    /// clone of that validated registry, including the validation error if
    /// the bundled file were ever malformed.
    pub fn bundled() -> Result<CommunityMappings, MappingError> {
        static BUNDLED: LazyLock<Result<CommunityMappings, MappingError>> =
            LazyLock::new(|| parse_mappings(BUNDLED_JSON));
        LazyLock::force(&BUNDLED).clone()
    }
}

/// Loads the bundled community mappings, parsing the compiled-in file once.
pub fn bundled() -> Result<CommunityMappings, MappingError> {
    CommunityMappings::bundled()
}

/// Longest accepted mapping label in bytes.
pub const MAX_LABEL_BYTES: usize = 128;
/// Longest accepted provenance string in bytes.
pub const MAX_PROVENANCE_BYTES: usize = 256;
/// Most groups a registry may declare.
pub const MAX_GROUPS: usize = 512;
/// Most members one group may declare.
pub const MAX_MEMBERS: usize = 32;

fn validate_group(
    group: &MappingGroup,
    owners: &mut HashMap<PackageRef, String>,
) -> Result<(), MappingError> {
    if group.label.trim().is_empty() {
        return Err(MappingError::InvalidGroup {
            reason: "mapping group label is empty".to_owned(),
        });
    }
    if group.label.len() > MAX_LABEL_BYTES {
        return Err(MappingError::InvalidGroup {
            reason: format!("mapping group label exceeds {MAX_LABEL_BYTES} bytes"),
        });
    }
    if group.label.chars().any(char::is_control) {
        return Err(MappingError::InvalidGroup {
            reason: "mapping group label contains control characters".to_owned(),
        });
    }
    if group.provenance.trim().is_empty() {
        let label = &group.label;
        return Err(MappingError::InvalidGroup {
            reason: format!("mapping group '{label}' has no provenance"),
        });
    }
    if group.provenance.len() > MAX_PROVENANCE_BYTES {
        return Err(MappingError::InvalidGroup {
            reason: format!("mapping group provenance exceeds {MAX_PROVENANCE_BYTES} bytes"),
        });
    }
    if group.provenance.chars().any(char::is_control) {
        return Err(MappingError::InvalidGroup {
            reason: "mapping group provenance contains control characters".to_owned(),
        });
    }
    if group.members.len() < 2 {
        return Err(MappingError::TooFewMembers {
            label: group.label.clone(),
        });
    }
    if group.members.len() > MAX_MEMBERS {
        let label = &group.label;
        return Err(MappingError::InvalidGroup {
            reason: format!("mapping group '{label}' lists more than {MAX_MEMBERS} members"),
        });
    }
    for member in &group.members {
        if let Some(first_label) = owners.get(member) {
            return Err(MappingError::DuplicateMember {
                provider: member.provider,
                source_id: member.source.as_str().to_owned(),
                id: member.id.as_str().to_owned(),
                first_label: first_label.clone(),
                second_label: group.label.clone(),
            });
        }
        owners.insert(member.clone(), group.label.clone());
    }
    Ok(())
}

fn parse_mappings(json: &str) -> Result<CommunityMappings, MappingError> {
    let document = JsonParser::new(json).parse_document()?;
    let root = document
        .as_object()
        .ok_or_else(|| MappingError::InvalidJson {
            reason: "root value must be an object".to_owned(),
        })?;
    let version_number = field(root, "version")
        .and_then(Json::as_number)
        .ok_or_else(|| MappingError::InvalidJson {
            reason: "missing integer 'version'".to_owned(),
        })?;
    let version = u32::try_from(version_number).map_err(|_| MappingError::InvalidJson {
        reason: "'version' is out of range".to_owned(),
    })?;
    if version != COMMUNITY_MAPPINGS_VERSION {
        return Err(MappingError::UnsupportedVersion {
            found: version,
            supported: COMMUNITY_MAPPINGS_VERSION,
        });
    }
    let entries = field(root, "mappings")
        .and_then(Json::as_array)
        .ok_or_else(|| MappingError::InvalidJson {
            reason: "missing 'mappings' array".to_owned(),
        })?;
    let mut mappings = Vec::with_capacity(entries.len());
    for entry in entries {
        mappings.push(parse_group(entry)?);
    }
    CommunityMappings::new(version, mappings)
}

fn parse_group(value: &Json) -> Result<MappingGroup, MappingError> {
    let object = value.as_object().ok_or_else(|| MappingError::InvalidJson {
        reason: "mapping group must be an object".to_owned(),
    })?;
    let label = required_string(object, "label", "mapping group")?;
    let provenance = required_string(object, "provenance", "mapping group")?;
    let members_value = field(object, "members")
        .and_then(Json::as_array)
        .ok_or_else(|| MappingError::InvalidJson {
            reason: "mapping group is missing a 'members' array".to_owned(),
        })?;
    if label.trim().is_empty() {
        return Err(MappingError::InvalidGroup {
            reason: "mapping group label is empty".to_owned(),
        });
    }
    if provenance.trim().is_empty() {
        return Err(MappingError::InvalidGroup {
            reason: format!("mapping group '{label}' has no provenance"),
        });
    }
    let mut members = Vec::with_capacity(members_value.len());
    for member in members_value {
        members.push(parse_member(&label, member)?);
    }
    Ok(MappingGroup {
        label,
        provenance,
        members,
    })
}

fn parse_member(label: &str, value: &Json) -> Result<PackageRef, MappingError> {
    let object = value
        .as_object()
        .ok_or_else(|| MappingError::InvalidMember {
            label: label.to_owned(),
            id: String::new(),
            reason: "member must be an object".to_owned(),
        })?;
    let context = format!("member of mapping group '{label}'");
    let provider_raw = required_string(object, "provider", &context)?;
    let source_raw = required_string(object, "source", &context)?;
    let id_raw = required_string(object, "id", &context)?;
    let provider = match provider_raw.as_str() {
        "winget" => ProviderKind::Winget,
        "scoop" => ProviderKind::Scoop,
        "msstore" | "store" => ProviderKind::MsStore,
        other => {
            return Err(MappingError::BadProvider {
                label: label.to_owned(),
                provider: other.to_owned(),
            });
        }
    };
    let source = SourceId::new(source_raw.clone()).map_err(|error| MappingError::BadSource {
        label: label.to_owned(),
        source_id: source_raw,
        reason: error.to_string(),
    })?;
    let id = PackageId::new(id_raw.clone()).map_err(|error| MappingError::InvalidMember {
        label: label.to_owned(),
        id: id_raw,
        reason: error.to_string(),
    })?;
    Ok(PackageRef::new(provider, source, id))
}

fn required_string(
    object: &[(String, Json)],
    name: &str,
    context: &str,
) -> Result<String, MappingError> {
    field(object, name)
        .and_then(Json::as_str)
        .map(str::to_owned)
        .ok_or_else(|| MappingError::InvalidJson {
            reason: format!("{context} is missing a string '{name}'"),
        })
}

fn field<'a>(object: &'a [(String, Json)], name: &str) -> Option<&'a Json> {
    object
        .iter()
        .rev()
        .find(|(key, _)| key == name)
        .map(|(_, value)| value)
}

#[derive(Debug)]
enum Json {
    Null,
    Bool,
    Number(u64),
    String(String),
    Array(Vec<Json>),
    Object(Vec<(String, Json)>),
}

impl Json {
    fn as_object(&self) -> Option<&[(String, Json)]> {
        match self {
            Self::Object(entries) => Some(entries),
            _ => None,
        }
    }

    fn as_array(&self) -> Option<&[Json]> {
        match self {
            Self::Array(items) => Some(items),
            _ => None,
        }
    }

    fn as_str(&self) -> Option<&str> {
        match self {
            Self::String(value) => Some(value),
            _ => None,
        }
    }

    fn as_number(&self) -> Option<u64> {
        match self {
            Self::Number(value) => Some(*value),
            _ => None,
        }
    }
}

struct JsonParser<'a> {
    input: &'a str,
    bytes: &'a [u8],
    pos: usize,
}

impl<'a> JsonParser<'a> {
    fn new(input: &'a str) -> Self {
        Self {
            input,
            bytes: input.as_bytes(),
            pos: 0,
        }
    }

    fn parse_document(&mut self) -> Result<Json, MappingError> {
        self.skip_whitespace();
        let value = self.parse_value(0)?;
        self.skip_whitespace();
        if self.pos != self.bytes.len() {
            return Err(self.error("trailing characters after JSON value"));
        }
        Ok(value)
    }

    fn parse_value(&mut self, depth: usize) -> Result<Json, MappingError> {
        if depth > 64 {
            return Err(self.error("JSON nesting is too deep"));
        }
        self.skip_whitespace();
        match self.peek() {
            Some(b'{') => self.parse_object(depth),
            Some(b'[') => self.parse_array(depth),
            Some(b'"') => self.parse_string().map(Json::String),
            Some(b't') => {
                self.expect_literal("true")?;
                Ok(Json::Bool)
            }
            Some(b'f') => {
                self.expect_literal("false")?;
                Ok(Json::Bool)
            }
            Some(b'n') => {
                self.expect_literal("null")?;
                Ok(Json::Null)
            }
            Some(b'-') => Err(self.error("negative numbers are not supported")),
            Some(b'0'..=b'9') => self.parse_number().map(Json::Number),
            Some(_) => Err(self.error("unexpected character")),
            None => Err(self.error("unexpected end of input")),
        }
    }

    fn parse_object(&mut self, depth: usize) -> Result<Json, MappingError> {
        self.pos += 1;
        let mut entries = Vec::new();
        self.skip_whitespace();
        if self.peek() == Some(b'}') {
            self.pos += 1;
            return Ok(Json::Object(entries));
        }
        loop {
            self.skip_whitespace();
            if self.peek() != Some(b'"') {
                return Err(self.error("expected string object key"));
            }
            let key = self.parse_string()?;
            self.skip_whitespace();
            if self.peek() != Some(b':') {
                return Err(self.error("expected ':' after object key"));
            }
            self.pos += 1;
            let value = self.parse_value(depth + 1)?;
            entries.push((key, value));
            self.skip_whitespace();
            match self.peek() {
                Some(b',') => self.pos += 1,
                Some(b'}') => {
                    self.pos += 1;
                    return Ok(Json::Object(entries));
                }
                _ => return Err(self.error("expected ',' or '}' in object")),
            }
        }
    }

    fn parse_array(&mut self, depth: usize) -> Result<Json, MappingError> {
        self.pos += 1;
        let mut items = Vec::new();
        self.skip_whitespace();
        if self.peek() == Some(b']') {
            self.pos += 1;
            return Ok(Json::Array(items));
        }
        loop {
            let value = self.parse_value(depth + 1)?;
            items.push(value);
            self.skip_whitespace();
            match self.peek() {
                Some(b',') => self.pos += 1,
                Some(b']') => {
                    self.pos += 1;
                    return Ok(Json::Array(items));
                }
                _ => return Err(self.error("expected ',' or ']' in array")),
            }
        }
    }

    fn parse_number(&mut self) -> Result<u64, MappingError> {
        let start = self.pos;
        while matches!(self.peek(), Some(b'0'..=b'9')) {
            self.pos += 1;
        }
        if matches!(self.peek(), Some(b'.' | b'e' | b'E')) {
            return Err(self.error("non-integer numbers are not supported"));
        }
        self.input[start..self.pos]
            .parse::<u64>()
            .map_err(|_| self.error("number is out of range"))
    }

    fn parse_string(&mut self) -> Result<String, MappingError> {
        if self.peek() != Some(b'"') {
            return Err(self.error("expected string"));
        }
        self.pos += 1;
        let mut output = String::new();
        while let Some(byte) = self.peek() {
            match byte {
                b'"' => {
                    self.pos += 1;
                    return Ok(output);
                }
                b'\\' => {
                    self.pos += 1;
                    let escape = self
                        .peek()
                        .ok_or_else(|| self.error("unterminated escape sequence"))?;
                    self.pos += 1;
                    match escape {
                        b'"' => output.push('"'),
                        b'\\' => output.push('\\'),
                        b'/' => output.push('/'),
                        b'b' => output.push('\u{0008}'),
                        b'f' => output.push('\u{000c}'),
                        b'n' => output.push('\n'),
                        b'r' => output.push('\r'),
                        b't' => output.push('\t'),
                        b'u' => output.push(self.parse_unicode_escape()?),
                        _ => return Err(self.error("invalid escape sequence")),
                    }
                }
                0x00..=0x1f => return Err(self.error("control character in string")),
                _ => {
                    let character = self.input[self.pos..]
                        .chars()
                        .next()
                        .ok_or_else(|| self.error("unexpected end of string"))?;
                    self.pos += character.len_utf8();
                    output.push(character);
                }
            }
        }
        Err(self.error("unterminated string"))
    }

    fn parse_unicode_escape(&mut self) -> Result<char, MappingError> {
        let first = self.parse_hex_quad()?;
        let code = if (0xD800..=0xDBFF).contains(&first) {
            if self.peek() != Some(b'\\') || self.bytes.get(self.pos + 1) != Some(&b'u') {
                return Err(self.error("unpaired high surrogate in unicode escape"));
            }
            self.pos += 2;
            let second = self.parse_hex_quad()?;
            if !(0xDC00..=0xDFFF).contains(&second) {
                return Err(self.error("invalid low surrogate in unicode escape"));
            }
            0x1_0000 + ((first - 0xD800) << 10) + (second - 0xDC00)
        } else if (0xDC00..=0xDFFF).contains(&first) {
            return Err(self.error("unpaired low surrogate in unicode escape"));
        } else {
            first
        };
        char::from_u32(code).ok_or_else(|| self.error("invalid unicode scalar value"))
    }

    fn parse_hex_quad(&mut self) -> Result<u32, MappingError> {
        let mut value = 0u32;
        for _ in 0..4 {
            let byte = self
                .peek()
                .ok_or_else(|| self.error("truncated unicode escape"))?;
            let digit = match byte {
                b'0'..=b'9' => u32::from(byte - b'0'),
                b'a'..=b'f' => u32::from(byte - b'a') + 10,
                b'A'..=b'F' => u32::from(byte - b'A') + 10,
                _ => return Err(self.error("invalid unicode escape")),
            };
            self.pos += 1;
            value = value * 16 + digit;
        }
        Ok(value)
    }

    fn expect_literal(&mut self, literal: &str) -> Result<(), MappingError> {
        if self.input[self.pos..].starts_with(literal) {
            self.pos += literal.len();
            Ok(())
        } else {
            Err(self.error("invalid literal"))
        }
    }

    fn skip_whitespace(&mut self) {
        while matches!(self.peek(), Some(b' ' | b'\t' | b'\n' | b'\r')) {
            self.pos += 1;
        }
    }

    fn peek(&self) -> Option<u8> {
        self.bytes.get(self.pos).copied()
    }

    fn error(&self, reason: &str) -> MappingError {
        let pos = self.pos;
        MappingError::InvalidJson {
            reason: format!("{reason} at byte {pos}"),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{grouping::IdentityRegistry, package::CatalogApp};

    fn package(provider: ProviderKind, source: &str, id: &str) -> PackageRef {
        PackageRef::new(
            provider,
            SourceId::new(source).unwrap(),
            PackageId::new(id).unwrap(),
        )
    }

    fn winget(id: &str) -> PackageRef {
        package(ProviderKind::Winget, "winget", id)
    }

    fn scoop(id: &str) -> PackageRef {
        package(ProviderKind::Scoop, "main", id)
    }

    fn app(name: &str, members: Vec<PackageRef>) -> CatalogApp {
        CatalogApp::new(name, members).unwrap()
    }

    fn group(label: &str, members: Vec<PackageRef>) -> MappingGroup {
        MappingGroup::new(label, "maintainer-curated", members).unwrap()
    }

    fn parse(json: &str) -> Result<CommunityMappings, MappingError> {
        parse_mappings(json)
    }

    #[test]
    fn bundled_file_parses_and_is_versioned() {
        let bundled = CommunityMappings::bundled().unwrap();
        assert_eq!(bundled.version(), COMMUNITY_MAPPINGS_VERSION);
        assert!(bundled.mappings().len() >= 2);

        let git = bundled
            .mappings()
            .iter()
            .find(|group| group.label == "Git")
            .unwrap();
        assert_eq!(git.provenance, "maintainer-curated");
        assert!(git.members.contains(&winget("Git.Git")));
        assert!(git.members.contains(&scoop("git")));

        let seven_zip = bundled
            .mappings()
            .iter()
            .find(|group| group.label == "7-Zip")
            .unwrap();
        assert_eq!(seven_zip.provenance, "maintainer-curated");
        assert!(seven_zip.members.contains(&winget("7zip.7zip")));
        assert!(seven_zip.members.contains(&scoop("7zip")));

        for group in bundled.mappings() {
            assert!(!group.label.trim().is_empty());
            assert!(!group.provenance.trim().is_empty());
            assert!(group.members.len() >= 2);
        }
    }

    #[test]
    fn bundled_and_free_function_agree() {
        assert_eq!(
            CommunityMappings::bundled().unwrap(),
            super::bundled().unwrap()
        );
    }

    #[test]
    fn unsupported_version_is_rejected() {
        let error = parse(r#"{"version": 2, "mappings": []}"#).unwrap_err();
        assert_eq!(
            error,
            MappingError::UnsupportedVersion {
                found: 2,
                supported: COMMUNITY_MAPPINGS_VERSION,
            }
        );
        assert_eq!(
            CommunityMappings::new(0, Vec::new()),
            Err(MappingError::UnsupportedVersion {
                found: 0,
                supported: COMMUNITY_MAPPINGS_VERSION,
            })
        );
    }

    #[test]
    fn duplicate_member_across_groups_is_rejected() {
        let json = r#"{
            "version": 1,
            "mappings": [
                {
                    "label": "First",
                    "provenance": "test",
                    "members": [
                        {"provider": "winget", "source": "winget", "id": "Git.Git"},
                        {"provider": "scoop", "source": "main", "id": "git"}
                    ]
                },
                {
                    "label": "Second",
                    "provenance": "test",
                    "members": [
                        {"provider": "winget", "source": "winget", "id": "Git.Git"},
                        {"provider": "scoop", "source": "main", "id": "git-with-openssh"}
                    ]
                }
            ]
        }"#;
        let error = parse(json).unwrap_err();
        assert_eq!(
            error,
            MappingError::DuplicateMember {
                provider: ProviderKind::Winget,
                source_id: "winget".to_owned(),
                id: "Git.Git".to_owned(),
                first_label: "First".to_owned(),
                second_label: "Second".to_owned(),
            }
        );

        let mut owners = HashMap::new();
        let first = MappingGroup::new("First", "test", vec![winget("A.A"), scoop("a")]).unwrap();
        validate_group(&first, &mut owners).unwrap();
        let second = MappingGroup::new("Second", "test", vec![winget("A.A"), scoop("b")]).unwrap();
        assert!(matches!(
            validate_group(&second, &mut owners),
            Err(MappingError::DuplicateMember { .. })
        ));
    }

    #[test]
    fn single_member_group_is_rejected() {
        let one_member = r#"{
            "version": 1,
            "mappings": [
                {
                    "label": "Solo",
                    "provenance": "test",
                    "members": [
                        {"provider": "winget", "source": "winget", "id": "Git.Git"}
                    ]
                }
            ]
        }"#;
        assert_eq!(
            parse(one_member).unwrap_err(),
            MappingError::TooFewMembers {
                label: "Solo".to_owned(),
            }
        );

        let empty = r#"{
            "version": 1,
            "mappings": [
                {"label": "Empty", "provenance": "test", "members": []}
            ]
        }"#;
        assert_eq!(
            parse(empty).unwrap_err(),
            MappingError::TooFewMembers {
                label: "Empty".to_owned(),
            }
        );
        assert_eq!(
            MappingGroup::new("Solo", "test", vec![winget("Git.Git")]),
            Err(MappingError::TooFewMembers {
                label: "Solo".to_owned(),
            })
        );
    }

    #[test]
    fn malformed_members_are_rejected() {
        let bad_provider = r#"{
            "version": 1,
            "mappings": [
                {
                    "label": "Bad",
                    "provenance": "test",
                    "members": [
                        {"provider": "choco", "source": "choco", "id": "git"},
                        {"provider": "winget", "source": "winget", "id": "Git.Git"}
                    ]
                }
            ]
        }"#;
        assert_eq!(
            parse(bad_provider).unwrap_err(),
            MappingError::BadProvider {
                label: "Bad".to_owned(),
                provider: "choco".to_owned(),
            }
        );

        let bad_source = r#"{
            "version": 1,
            "mappings": [
                {
                    "label": "Bad",
                    "provenance": "test",
                    "members": [
                        {"provider": "scoop", "source": "has space", "id": "git"},
                        {"provider": "winget", "source": "winget", "id": "Git.Git"}
                    ]
                }
            ]
        }"#;
        assert!(matches!(
            parse(bad_source).unwrap_err(),
            MappingError::BadSource { .. }
        ));

        let empty_id = r#"{
            "version": 1,
            "mappings": [
                {
                    "label": "Bad",
                    "provenance": "test",
                    "members": [
                        {"provider": "scoop", "source": "main", "id": ""},
                        {"provider": "winget", "source": "winget", "id": "Git.Git"}
                    ]
                }
            ]
        }"#;
        assert!(matches!(
            parse(empty_id).unwrap_err(),
            MappingError::InvalidMember { .. }
        ));

        let malformed = r#"{"version": 1, "mappings": [}"#;
        assert!(matches!(
            parse(malformed).unwrap_err(),
            MappingError::InvalidJson { .. }
        ));
        let trailing = r#"{"version": 1, "mappings": []} extra"#;
        assert!(matches!(
            parse(trailing).unwrap_err(),
            MappingError::InvalidJson { .. }
        ));
    }

    fn registry(groups: &[MappingGroup], overrides: bool) -> IdentityRegistry {
        let mut registry = IdentityRegistry::new(COMMUNITY_MAPPINGS_VERSION);
        registry.apply_groups(groups, overrides).unwrap();
        registry
    }

    #[test]
    fn grouping_matches_exact_identities_not_names() {
        let registry = registry(
            &[group("Git", vec![winget("Git.Git"), scoop("git")])],
            false,
        );

        let other_source = package(ProviderKind::Winget, "winget-font", "Git.Git");
        let other_bucket = package(ProviderKind::Scoop, "extras", "git");
        let grouped = registry.group(vec![
            app("Git", vec![winget("Git.Git")]),
            app("Git", vec![other_source.clone()]),
            app("Git", vec![other_bucket.clone()]),
            app("Unrelated display name", vec![scoop("git")]),
            app("Git", vec![winget("GitHub.Git")]),
        ]);

        // First Git.Git and the differently named scoop git merge by exact
        // identity; same-name or same-id unmapped offerings stay separate.
        assert_eq!(grouped.len(), 4);
        assert_eq!(grouped[0].display_name(), "Git");
        assert_eq!(
            grouped[0].refs().to_vec(),
            vec![winget("Git.Git"), scoop("git")]
        );
        assert_eq!(grouped[1].refs().to_vec(), vec![other_source]);
        assert_eq!(grouped[2].refs().to_vec(), vec![other_bucket]);
        assert_eq!(grouped[3].refs().to_vec(), vec![winget("GitHub.Git")]);
    }

    #[test]
    fn local_groups_override_bundled_members() {
        let bundled = CommunityMappings::bundled().unwrap();
        let local = vec![group(
            "Local Git",
            vec![winget("Git.Git"), scoop("git-with-openssh")],
        )];
        let mut registry = IdentityRegistry::new(COMMUNITY_MAPPINGS_VERSION);
        registry.apply_groups(bundled.mappings(), false).unwrap();
        registry.apply_groups(&local, true).unwrap();

        let grouped = registry.group(vec![
            app("Git", vec![winget("Git.Git")]),
            app("Git with OpenSSH", vec![scoop("git-with-openssh")]),
            app("Git", vec![scoop("git")]),
        ]);

        assert_eq!(grouped.len(), 2);
        assert_eq!(grouped[0].display_name(), "Local Git");
        assert_eq!(
            grouped[0].refs().to_vec(),
            vec![winget("Git.Git"), scoop("git-with-openssh")]
        );
        assert_eq!(grouped[1].refs().to_vec(), vec![scoop("git")]);
    }

    #[test]
    fn unmatched_apps_pass_through_untouched() {
        let unmatched = app("Acme Tool", vec![winget("Acme.Tool")])
            .with_summary("A tool")
            .with_version("1.2.3");
        let grouped = registry(&[], false).group(vec![unmatched.clone()]);
        assert_eq!(grouped, vec![unmatched]);
    }

    #[test]
    fn merged_apps_keep_first_metadata_and_dedup_refs() {
        let registry = registry(
            &[group("Git", vec![winget("Git.Git"), scoop("git")])],
            false,
        );
        let first = app("Git for Windows", vec![winget("Git.Git")])
            .with_summary("Fast distributed version control")
            .with_version("2.56.1.2");
        let second = app("git", vec![scoop("git"), winget("Git.Git")]);

        let grouped = registry.group(vec![first, second]);
        assert_eq!(grouped.len(), 1);
        assert_eq!(grouped[0].display_name(), "Git");
        assert_eq!(
            grouped[0].summary(),
            Some("Fast distributed version control")
        );
        assert_eq!(grouped[0].version(), Some("2.56.1.2"));
        assert_eq!(
            grouped[0].refs().to_vec(),
            vec![winget("Git.Git"), scoop("git")]
        );
    }

    #[test]
    fn rejects_oversized_or_control_character_text() {
        let members = vec![winget("Git.Git"), scoop("git")];
        let long_label = "x".repeat(MAX_LABEL_BYTES + 1);
        assert!(matches!(
            MappingGroup::new(long_label, "test", members.clone()),
            Err(MappingError::InvalidGroup { .. })
        ));
        let long_provenance = "y".repeat(MAX_PROVENANCE_BYTES + 1);
        assert!(matches!(
            MappingGroup::new("Git", long_provenance, members.clone()),
            Err(MappingError::InvalidGroup { .. })
        ));
        assert!(matches!(
            MappingGroup::new("Git\u{7}", "test", members.clone()),
            Err(MappingError::InvalidGroup { .. })
        ));
        assert!(matches!(
            MappingGroup::new("Git", "test\u{0}", members),
            Err(MappingError::InvalidGroup { .. })
        ));
    }

    #[test]
    fn override_key_matches_the_canonical_member() {
        let registry = registry(
            &[group("Git", vec![winget("Git.Git"), scoop("git")])],
            false,
        );
        assert_eq!(
            registry
                .override_key_for(&scoop("git"))
                .map(|key| key.as_str()),
            Some("winget:6:winget:Git.Git")
        );
        assert!(registry.override_key_for(&scoop("other")).is_none());
    }
}
