//! Checks that interface strings used by the shell have translations in
//! every release language, that the translation tables stay in parity, and
//! that no translation is blank.

#[path = "../src/i18n.rs"]
mod i18n;

use std::collections::BTreeSet;

use arca_core::Language;

/// Parses one Rust string literal starting at `start` (the opening quote).
///
/// Returns the decoded contents and the byte index just past the closing
/// quote.
fn parse_string_literal(source: &str, start: usize) -> (String, usize) {
    let bytes = source.as_bytes();
    assert_eq!(
        bytes.get(start),
        Some(&b'"'),
        "expected a string literal at byte {start}"
    );
    let mut out = String::new();
    let mut i = start + 1;
    let mut chunk_start = i;
    while i < bytes.len() {
        match bytes[i] {
            b'"' => {
                out.push_str(&source[chunk_start..i]);
                return (out, i + 1);
            }
            b'\\' => {
                out.push_str(&source[chunk_start..i]);
                let Some(&escape) = bytes.get(i + 1) else {
                    panic!("unterminated escape in string literal at byte {i}");
                };
                match escape {
                    b'"' => {
                        out.push('"');
                        i += 2;
                    }
                    b'\\' => {
                        out.push('\\');
                        i += 2;
                    }
                    b'\'' => {
                        out.push('\'');
                        i += 2;
                    }
                    b'n' => {
                        out.push('\n');
                        i += 2;
                    }
                    b'r' => {
                        out.push('\r');
                        i += 2;
                    }
                    b't' => {
                        out.push('\t');
                        i += 2;
                    }
                    b'0' => {
                        out.push('\0');
                        i += 2;
                    }
                    b'u' => {
                        assert!(
                            bytes.get(i + 2) == Some(&b'{'),
                            "malformed unicode escape at byte {i}"
                        );
                        let rest = &source[i + 3..];
                        let Some(close) = rest.find('}') else {
                            panic!("unterminated unicode escape at byte {i}");
                        };
                        let hex = &rest[..close];
                        let Ok(code) = u32::from_str_radix(hex, 16) else {
                            panic!("invalid unicode escape {{ {hex} }} at byte {i}");
                        };
                        let Some(ch) = char::from_u32(code) else {
                            panic!("invalid unicode scalar {code:#x} at byte {i}");
                        };
                        out.push(ch);
                        i += 3 + close + 1;
                    }
                    other => panic!("unsupported string escape \\{} at byte {i}", other as char),
                }
                chunk_start = i;
            }
            _ => i += 1,
        }
    }
    panic!("unterminated string literal starting at byte {start}");
}

fn skip_whitespace(source: &str, index: &mut usize) {
    let bytes = source.as_bytes();
    while *index < bytes.len() && bytes[*index].is_ascii_whitespace() {
        *index += 1;
    }
}

/// Extracts `(english key, zh-CN translation)` arms from `src/i18n.rs`.
fn zh_table_entries() -> Vec<(String, String)> {
    let source = include_str!("../src/i18n.rs");
    let marker = "Language::ZhCn => match english {";
    let Some(marker_at) = source.find(marker) else {
        panic!("could not find the zh-CN match table in i18n.rs");
    };
    let table = &source[marker_at + marker.len()..];
    let Some(end) = table.rfind("other => other,") else {
        panic!("could not find the fallback arm in the zh-CN match table");
    };
    let body = &table[..end];
    let bytes = body.as_bytes();
    let mut entries = Vec::new();
    let mut i = 0;
    loop {
        skip_whitespace(body, &mut i);
        if i >= bytes.len() {
            break;
        }
        let (key, next) = parse_string_literal(body, i);
        i = next;
        skip_whitespace(body, &mut i);
        assert!(
            body[i..].starts_with("=>"),
            "expected `=>` after key {key:?} at byte {i}"
        );
        i += 2;
        skip_whitespace(body, &mut i);
        let value = if bytes.get(i) == Some(&b'{') {
            i += 1;
            skip_whitespace(body, &mut i);
            let (value, next) = parse_string_literal(body, i);
            i = next;
            skip_whitespace(body, &mut i);
            assert_eq!(
                bytes.get(i),
                Some(&b'}'),
                "expected `}}` after translation of {key:?}"
            );
            i += 1;
            value
        } else {
            let (value, next) = parse_string_literal(body, i);
            i = next;
            value
        };
        entries.push((key, value));
        skip_whitespace(body, &mut i);
        if bytes.get(i) == Some(&b',') {
            i += 1;
        }
    }
    entries
}

/// Extracts every string literal passed directly to `.t("...")` in
/// `src/shell.rs`.
fn shell_translation_keys() -> Vec<String> {
    let source = include_str!("../src/shell.rs");
    let bytes = source.as_bytes();
    let mut keys = Vec::new();
    let mut i = 0;
    while i + 3 <= bytes.len() {
        if &bytes[i..i + 3] == b".t(" {
            let mut j = i + 3;
            skip_whitespace(source, &mut j);
            if bytes.get(j) == Some(&b'"') {
                let (key, next) = parse_string_literal(source, j);
                let mut after = next;
                skip_whitespace(source, &mut after);
                if bytes.get(after) == Some(&b',') {
                    after += 1;
                    skip_whitespace(source, &mut after);
                }
                assert_eq!(
                    bytes.get(after),
                    Some(&b')'),
                    "malformed .t() call for key {key:?}"
                );
                keys.push(key);
                i = after + 1;
                continue;
            }
        }
        i += 1;
    }
    keys
}

/// Extracts every `(singular, plural)` pair passed to `.tn("...", "...", n)` in
/// `src/shell.rs`.
fn shell_plural_pairs() -> Vec<(String, String)> {
    let source = include_str!("../src/shell.rs");
    let bytes = source.as_bytes();
    let mut pairs = Vec::new();
    let mut i = 0;
    while i + 4 <= bytes.len() {
        if &bytes[i..i + 4] == b".tn(" {
            let mut j = i + 4;
            skip_whitespace(source, &mut j);
            let (singular, next) = parse_string_literal(source, j);
            j = next;
            skip_whitespace(source, &mut j);
            assert_eq!(
                bytes.get(j),
                Some(&b','),
                "expected a second template for the plural pair {singular:?}"
            );
            j += 1;
            skip_whitespace(source, &mut j);
            let (plural, next) = parse_string_literal(source, j);
            pairs.push((singular, plural));
            i = next;
            continue;
        }
        i += 1;
    }
    pairs
}

/// Leaks a test key into a `'static` string so it can be passed to the
/// `'static` translation API.
fn static_key(key: &str) -> &'static str {
    String::from(key).leak()
}

#[test]
fn shell_keys_resolve_in_both_languages() {
    let entries = zh_table_entries();
    let zh: std::collections::BTreeMap<&str, &str> = entries
        .iter()
        .map(|(key, value)| (key.as_str(), value.as_str()))
        .collect();
    let shell_keys: BTreeSet<String> = shell_translation_keys().into_iter().collect();
    assert!(
        !shell_keys.is_empty(),
        "no .t(\"...\") keys found in shell.rs"
    );

    for key in &shell_keys {
        let static_key = static_key(key);

        let english = i18n::tr(Language::En, static_key);
        assert_eq!(
            english, key,
            "English must expose shell key {key:?} unchanged"
        );
        assert!(
            !english.trim().is_empty(),
            "empty English rendering for shell key {key:?}"
        );

        let Some(translated) = zh.get(key.as_str()) else {
            panic!("shell key {key:?} is missing from the zh-CN table");
        };
        let chinese = i18n::tr(Language::ZhCn, static_key);
        assert_eq!(
            chinese, *translated,
            "zh-CN runtime translation for shell key {key:?} does not match the table"
        );
        assert!(
            !chinese.trim().is_empty(),
            "empty zh-CN translation for shell key {key:?}"
        );
    }
}

#[test]
fn en_and_zh_tables_expose_the_same_key_set() {
    let entries = zh_table_entries();
    assert!(!entries.is_empty(), "zh-CN translation table is empty");

    let en_keys: BTreeSet<String> = entries
        .iter()
        .filter_map(|(key, _)| {
            let key_static = static_key(key);
            (i18n::tr(Language::En, key_static) == key.as_str()).then(|| key.clone())
        })
        .collect();
    let zh_keys: BTreeSet<String> = entries
        .iter()
        .filter_map(|(key, value)| {
            let key_static = static_key(key);
            (i18n::tr(Language::ZhCn, key_static) == value.as_str()).then(|| key.clone())
        })
        .collect();

    assert_eq!(
        en_keys.len(),
        entries.len(),
        "zh-CN table contains duplicate keys or keys English does not expose"
    );
    assert_eq!(
        en_keys, zh_keys,
        "English and zh-CN tables expose different key sets"
    );
}

#[test]
fn no_translation_is_empty() {
    let entries = zh_table_entries();
    assert!(!entries.is_empty(), "zh-CN translation table is empty");

    for (key, value) in &entries {
        assert!(!key.trim().is_empty(), "blank translation key in table");
        assert!(
            !value.trim().is_empty(),
            "empty zh-CN translation for key {key:?}"
        );
        let key_static = static_key(key);
        assert!(
            !i18n::tr(Language::En, key_static).trim().is_empty(),
            "empty English rendering for key {key:?}"
        );
        assert!(
            !i18n::tr(Language::ZhCn, key_static).trim().is_empty(),
            "empty zh-CN rendering for key {key:?}"
        );
    }
}

#[test]
fn a_count_picks_the_singular_template_for_one() {
    for language in arca_core::RELEASE_LANGUAGES {
        let singular = static_key("{count} package");
        let plural = static_key("{count} packages");
        assert_eq!(
            i18n::plural(language, singular, plural, 1),
            if language == Language::ZhCn {
                "{count} 个包"
            } else {
                "{count} package"
            }
        );
        assert_eq!(
            i18n::plural(language, singular, plural, 2),
            if language == Language::ZhCn {
                "{count} 个包"
            } else {
                "{count} packages"
            }
        );
        assert_eq!(
            i18n::plural(language, singular, plural, 0),
            i18n::plural(language, singular, plural, 2),
            "zero takes the plural, as English does"
        );
    }
}

#[test]
fn every_plural_pair_is_translated() {
    let entries = zh_table_entries();
    let zh: std::collections::BTreeMap<&str, &str> = entries
        .iter()
        .map(|(key, value)| (key.as_str(), value.as_str()))
        .collect();
    let pairs = shell_plural_pairs();
    assert!(!pairs.is_empty(), "no .tn(singular, plural, n) pairs found");

    for (singular, plural) in &pairs {
        assert_ne!(
            singular, plural,
            "a plural pair repeats the same template {singular:?}"
        );
        for key in [singular, plural] {
            assert!(
                zh.contains_key(key.as_str()),
                "plural template {key:?} is missing from the zh-CN table"
            );
            let translated = i18n::tr(Language::ZhCn, static_key(key));
            assert!(
                !translated.trim().is_empty(),
                "empty zh-CN translation for {key:?}"
            );
        }
    }
}
