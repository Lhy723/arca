//! Dependency-free formatter for the user-visible diagnostics report.
//!
//! The report is plain text intended for copying to the clipboard from a
//! future Settings action. Call [`DiagnosticsReport::redact`] before exposing
//! it: source details, job targets and notes can contain local paths, and
//! redaction replaces user-profile prefixes with `<user>`.
//!
//! The report never includes command lines, tokens, credentials or
//! environment-variable values. Callers must populate the fields with curated,
//! non-secret values; the formatter does not scrub arbitrary secrets.
//!
//! Rendered output is capped at [`MAX_SOURCES`] sources, [`MAX_JOBS`] jobs,
//! [`MAX_METRICS`] metrics, [`MAX_NOTES`] notes and [`MAX_REPORT_BYTES`] total
//! bytes. Anything dropped by a cap is marked by a final `[truncated]` line.

use crate::package::ProviderKind;

/// Maximum number of source entries rendered.
pub const MAX_SOURCES: usize = 64;
/// Maximum number of job entries rendered.
pub const MAX_JOBS: usize = 128;
/// Maximum number of metric entries rendered.
pub const MAX_METRICS: usize = 64;
/// Maximum number of note entries rendered.
pub const MAX_NOTES: usize = 32;
/// Maximum size of the rendered report in bytes.
pub const MAX_REPORT_BYTES: usize = 8 * 1024;
/// Final line emitted when any cap dropped content.
pub const TRUNCATION_MARKER: &str = "[truncated]";

const USER_PLACEHOLDER: &str = "<user>";

/// A diagnostics snapshot for one provider source.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct SourceReport {
    /// Which provider the entry describes.
    pub provider: ProviderKind,
    /// Observed source state, such as `ready` or `missing`.
    pub state: String,
    /// Detected manager or source version, when known.
    pub version: Option<String>,
    /// Additional non-secret context; may contain a local path that
    /// [`DiagnosticsReport::redact`] replaces.
    pub detail: Option<String>,
}

/// A job as shown in the diagnostics report.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct JobReport {
    /// Operation kind, such as `install` or `update`.
    pub kind: String,
    /// Target package or source; may contain a local path that
    /// [`DiagnosticsReport::redact`] replaces.
    pub target: String,
    /// Current job state, such as `running` or `succeeded`.
    pub state: String,
}

/// User-visible diagnostics snapshot.
///
/// Entries keep insertion order. The report never includes command lines,
/// tokens, credentials or environment-variable values.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct DiagnosticsReport {
    /// Running Arca version.
    pub app_version: String,
    /// Operating system description.
    pub os: String,
    /// Provider source states.
    pub sources: Vec<SourceReport>,
    /// Named numeric counters.
    pub metrics: Vec<(String, u64)>,
    /// Recent or active jobs.
    pub jobs: Vec<JobReport>,
    /// Free-form notes; may contain local paths that
    /// [`DiagnosticsReport::redact`] replaces.
    pub notes: Vec<String>,
}

impl DiagnosticsReport {
    /// Renders the report as stable plain text.
    ///
    /// Layout: `Arca diagnostics`, application version and OS lines, then the
    /// `Sources:`, `Jobs:`, `Metrics:` and `Notes:` sections in that order.
    /// Insertion order is preserved within each section, and every section
    /// header is emitted even when the section is empty.
    ///
    /// At most [`MAX_SOURCES`] sources, [`MAX_JOBS`] jobs, [`MAX_METRICS`]
    /// metrics and [`MAX_NOTES`] notes are rendered, and the result is capped
    /// at [`MAX_REPORT_BYTES`] bytes. Whenever a cap drops content, the
    /// output ends with a `[truncated]` line. The method does not mutate the
    /// report; call [`DiagnosticsReport::redact`] first when the output may
    /// contain local paths.
    pub fn render(&self) -> String {
        let mut lines = Vec::new();
        let mut truncated = false;

        lines.push("Arca diagnostics".to_owned());
        lines.push(format!("App version: {}", self.app_version));
        lines.push(format!("OS: {}", self.os));

        lines.push("Sources:".to_owned());
        for source in self.sources.iter().take(MAX_SOURCES) {
            let mut line = format!("  - {}: state={}", source.provider.as_str(), source.state);
            if let Some(version) = &source.version {
                line.push_str(", version=");
                line.push_str(version);
            }
            if let Some(detail) = &source.detail {
                line.push_str(", detail=");
                line.push_str(detail);
            }
            lines.push(line);
        }
        truncated |= self.sources.len() > MAX_SOURCES;

        lines.push("Jobs:".to_owned());
        for job in self.jobs.iter().take(MAX_JOBS) {
            lines.push(format!(
                "  - {}: state={}, target={}",
                job.kind, job.state, job.target
            ));
        }
        truncated |= self.jobs.len() > MAX_JOBS;

        lines.push("Metrics:".to_owned());
        for (name, value) in self.metrics.iter().take(MAX_METRICS) {
            lines.push(format!("  - {name}: {value}"));
        }
        truncated |= self.metrics.len() > MAX_METRICS;

        lines.push("Notes:".to_owned());
        for note in self.notes.iter().take(MAX_NOTES) {
            lines.push(format!("  - {note}"));
        }
        truncated |= self.notes.len() > MAX_NOTES;

        if !fits(&lines, truncated) {
            truncated = true;
            while !lines.is_empty() && !fits(&lines, true) {
                lines.pop();
            }
        }

        let mut output = lines.join("\n");
        if !output.is_empty() {
            output.push('\n');
        }
        if truncated {
            output.push_str(TRUNCATION_MARKER);
            output.push('\n');
        }
        output
    }

    /// Redacts local user-path prefixes in every path-like string field.
    ///
    /// Applies [`redact_path`] to each source `detail`, each job `target` and
    /// every note. Non-path fields are left untouched.
    pub fn redact(&mut self) {
        for source in &mut self.sources {
            if let Some(detail) = &mut source.detail {
                *detail = redact_path(detail);
            }
        }
        for job in &mut self.jobs {
            job.target = redact_path(&job.target);
        }
        for note in &mut self.notes {
            *note = redact_path(note);
        }
    }
}

/// Replaces every user-profile path in `text` with `<user>` placeholders.
///
/// Recognized prefixes are `<drive>:\Users\<name>`, `<drive>:/Users/<name>`,
/// `/home/<name>` and `/Users/<name>`, anywhere in the text, so a note such as
/// `preferences: C:\Users\alice\...` is redacted too. The drive and `Users`
/// parts match case-insensitively, `\\?\` extended prefixes are handled, and
/// the `<name>` segment ends at the next `\` or `/`, which keeps the rest of the
/// path readable.
pub fn redact_path(text: &str) -> String {
    let mut out = String::with_capacity(text.len());
    let mut rest = text;
    while let Some((start, prefix_len)) = earliest_prefix(rest) {
        let tail = &rest[start + prefix_len..];
        let end = tail.find(['\\', '/']).unwrap_or(tail.len());
        if end == 0 {
            // `<drive>:\Users\` with nothing after it names no user.
            out.push_str(&rest[..start + prefix_len]);
            rest = tail;
            continue;
        }
        out.push_str(&rest[..start]);
        out.push_str(USER_PLACEHOLDER);
        rest = &tail[end..];
    }
    out.push_str(rest);
    out
}

/// Finds the earliest recognizable user-profile prefix in `text` and returns
/// its byte offset and the byte length of the prefix through its final separator.
fn earliest_prefix(text: &str) -> Option<(usize, usize)> {
    for (index, _) in text.char_indices() {
        let tail = &text[index..];
        if let Some(len) = windows_prefix_len(tail) {
            return Some((index, len));
        }
        if tail.starts_with("/home/") {
            return Some((index, "/home/".len()));
        }
        if tail.starts_with("/Users/") {
            return Some((index, "/Users/".len()));
        }
    }
    None
}

/// Matches `<drive>:\Users\`, `<drive>:/Users/`, with or without the `\\?\`
/// extended prefix; the drive letter, separators and `Users` may differ in case.
fn windows_prefix_len(tail: &str) -> Option<usize> {
    let bytes = tail.as_bytes();
    let mut index = 0;
    if bytes.starts_with(br"\\?\") {
        index += 4;
    }
    if !bytes.get(index)?.is_ascii_alphabetic() || *bytes.get(index + 1)? != b':' {
        return None;
    }
    index += 2;
    if !matches!(bytes.get(index), Some(b'\\' | b'/')) {
        return None;
    }
    index += 1;
    if !bytes.get(index..index + 5)?.eq_ignore_ascii_case(b"Users") {
        return None;
    }
    index += 5;
    if !matches!(bytes.get(index), Some(b'\\' | b'/')) {
        return None;
    }
    Some(index + 1)
}

fn fits(lines: &[String], marker: bool) -> bool {
    let content: usize = lines.iter().map(|line| line.len() + 1).sum();
    let marker = if marker {
        TRUNCATION_MARKER.len() + 1
    } else {
        0
    };
    content + marker <= MAX_REPORT_BYTES
}

#[cfg(test)]
mod tests {
    use super::{
        DiagnosticsReport, JobReport, MAX_JOBS, MAX_METRICS, MAX_NOTES, MAX_REPORT_BYTES,
        MAX_SOURCES, ProviderKind, SourceReport, TRUNCATION_MARKER, redact_path,
    };

    fn sample() -> DiagnosticsReport {
        DiagnosticsReport {
            app_version: "1.2.3".to_owned(),
            os: "Windows 11 x64".to_owned(),
            sources: vec![
                SourceReport {
                    provider: ProviderKind::Winget,
                    state: "ready".to_owned(),
                    version: Some("1.10.0".to_owned()),
                    detail: Some(r"C:\ProgramData\Arca".to_owned()),
                },
                SourceReport {
                    provider: ProviderKind::Scoop,
                    state: "missing".to_owned(),
                    version: None,
                    detail: None,
                },
            ],
            metrics: vec![
                ("sources_ready".to_owned(), 2),
                ("jobs_active".to_owned(), 1),
            ],
            jobs: vec![
                JobReport {
                    kind: "install".to_owned(),
                    target: "Git.Git".to_owned(),
                    state: "running".to_owned(),
                },
                JobReport {
                    kind: "update".to_owned(),
                    target: "7zip.7zip".to_owned(),
                    state: "queued".to_owned(),
                },
            ],
            notes: vec!["offline cache used".to_owned(), "second note".to_owned()],
        }
    }

    #[test]
    fn render_preserves_layout_and_insertion_order() {
        let report = sample();
        let expected = "\
Arca diagnostics
App version: 1.2.3
OS: Windows 11 x64
Sources:
  - winget: state=ready, version=1.10.0, detail=C:\\ProgramData\\Arca
  - scoop: state=missing
Jobs:
  - install: state=running, target=Git.Git
  - update: state=queued, target=7zip.7zip
Metrics:
  - sources_ready: 2
  - jobs_active: 1
Notes:
  - offline cache used
  - second note
";
        assert_eq!(report.render(), expected);
    }

    #[test]
    fn render_keeps_empty_section_headers() {
        let report = DiagnosticsReport {
            app_version: "0.1.0".to_owned(),
            os: "Windows".to_owned(),
            ..DiagnosticsReport::default()
        };
        assert_eq!(
            report.render(),
            "Arca diagnostics\nApp version: 0.1.0\nOS: Windows\nSources:\nJobs:\nMetrics:\nNotes:\n"
        );
    }

    #[test]
    fn redact_path_replaces_windows_and_posix_user_prefixes() {
        assert_eq!(
            redact_path(r"C:\Users\alice\AppData\Local\Arca"),
            r"<user>\AppData\Local\Arca"
        );
        assert_eq!(redact_path(r"c:\users\Bob\file.txt"), r"<user>\file.txt");
        assert_eq!(redact_path(r"C:\Users\alone"), "<user>");
        assert_eq!(redact_path("/home/bob/.cache/arca"), "<user>/.cache/arca");
        assert_eq!(redact_path("/home/bob"), "<user>");
        assert_eq!(redact_path("/Users/carol/Library"), "<user>/Library");
        assert_eq!(redact_path("/Users/carol/"), "<user>/");
    }

    #[test]
    fn redact_path_leaves_paths_without_user_segment_unchanged() {
        for path in [
            r"C:\ProgramData\Arca",
            r"C:\Users",
            r"C:\Users\",
            "/opt/arca/bin",
            "/usr/local/bin",
            "/home/",
            "/home",
            "relative/path/file.txt",
            "package-id",
        ] {
            assert_eq!(
                redact_path(path),
                path,
                "path should stay unchanged: {path}"
            );
        }
    }

    #[test]
    fn redaction_scans_embedded_paths_and_variants() {
        for (input, expected) in [
            (
                r"preferences: C:\Users\alice\AppData\Roaming\Arca\preferences.json",
                "preferences: <user>\\AppData\\Roaming\\Arca\\preferences.json",
            ),
            (
                r"failed at \\?\C:\Users\bob\AppData\Local\Arca\logs",
                "failed at <user>\\AppData\\Local\\Arca\\logs",
            ),
            (
                "open c:/users/Carol/AppData/Local",
                "open <user>/AppData/Local",
            ),
            (
                "two paths: /home/dave/x and /Users/erin/y",
                "two paths: <user>/x and <user>/y",
            ),
            (
                r"UNC-style \\server\share\C:\Users\frank\z",
                r"UNC-style \\server\share\<user>\z",
            ),
        ] {
            assert_eq!(redact_path(input), expected, "input: {input}");
        }
    }

    #[test]
    fn render_caps_each_section() {
        let source = SourceReport {
            provider: ProviderKind::Winget,
            state: "ready".to_owned(),
            version: None,
            detail: None,
        };
        let job = JobReport {
            kind: "install".to_owned(),
            target: "Git.Git".to_owned(),
            state: "succeeded".to_owned(),
        };

        let overflow = DiagnosticsReport {
            sources: vec![source.clone(); MAX_SOURCES + 1],
            ..DiagnosticsReport::default()
        };
        let rendered = overflow.render();
        assert_eq!(
            rendered
                .lines()
                .filter(|l| l.starts_with("  - winget:"))
                .count(),
            MAX_SOURCES
        );
        assert_eq!(rendered.lines().last(), Some(TRUNCATION_MARKER));

        let overflow = DiagnosticsReport {
            jobs: vec![job.clone(); MAX_JOBS + 1],
            ..DiagnosticsReport::default()
        };
        let rendered = overflow.render();
        assert_eq!(
            rendered
                .lines()
                .filter(|l| l.starts_with("  - install:"))
                .count(),
            MAX_JOBS
        );
        assert_eq!(rendered.lines().last(), Some(TRUNCATION_MARKER));

        let overflow = DiagnosticsReport {
            metrics: vec![("counter".to_owned(), 1); MAX_METRICS + 1],
            ..DiagnosticsReport::default()
        };
        let rendered = overflow.render();
        assert_eq!(
            rendered
                .lines()
                .filter(|l| l.starts_with("  - counter:"))
                .count(),
            MAX_METRICS
        );
        assert_eq!(rendered.lines().last(), Some(TRUNCATION_MARKER));

        let overflow = DiagnosticsReport {
            notes: vec!["note".to_owned(); MAX_NOTES + 1],
            ..DiagnosticsReport::default()
        };
        let rendered = overflow.render();
        assert_eq!(
            rendered
                .lines()
                .filter(|l| l.starts_with("  - note"))
                .count(),
            MAX_NOTES
        );
        assert_eq!(rendered.lines().last(), Some(TRUNCATION_MARKER));

        let within_caps = DiagnosticsReport {
            sources: vec![source; 2],
            jobs: vec![job; 2],
            metrics: vec![("counter".to_owned(), 1); 2],
            notes: vec!["note".to_owned(); 2],
            ..DiagnosticsReport::default()
        };
        let rendered = within_caps.render();
        assert!(!rendered.lines().any(|l| l == TRUNCATION_MARKER));
        assert!(rendered.len() <= MAX_REPORT_BYTES);
    }

    #[test]
    fn render_truncates_at_byte_cap_with_final_marker() {
        let report = DiagnosticsReport {
            app_version: "1.2.3".to_owned(),
            os: "Windows 11 x64".to_owned(),
            notes: vec!["x".repeat(MAX_REPORT_BYTES * 2)],
            ..DiagnosticsReport::default()
        };
        let rendered = report.render();
        assert!(rendered.len() <= MAX_REPORT_BYTES);
        assert_eq!(rendered.lines().last(), Some(TRUNCATION_MARKER));
        assert!(rendered.ends_with("[truncated]\n"));
        assert!(rendered.starts_with("Arca diagnostics\n"));
    }

    #[test]
    fn redact_rewrites_all_path_like_fields() {
        let mut report = DiagnosticsReport {
            app_version: "1.2.3".to_owned(),
            os: "Windows 923".to_owned(),
            sources: vec![
                SourceReport {
                    provider: ProviderKind::Winget,
                    state: r"C:\Users\state-user\state".to_owned(),
                    version: Some("/home/version-user/version".to_owned()),
                    detail: Some(r"C:\Users\alice\AppData\Local\Arca\Logs".to_owned()),
                },
                SourceReport {
                    provider: ProviderKind::Scoop,
                    state: "missing".to_owned(),
                    version: None,
                    detail: None,
                },
            ],
            metrics: vec![(r"C:\Users\metric-user\metric".to_owned(), 7)],
            jobs: vec![JobReport {
                kind: "install".to_owned(),
                target: "/home/bob/.scoop/apps/git/current".to_owned(),
                state: "qi".to_owned(),
            }],
            notes: vec![
                r"C:\Users\carol\AppData\Roaming\Arca".to_owned(),
                "/Users/dave/Library/Logs/Arca".to_owned(),
                "/opt/arca/share".to_owned(),
            ],
        };

        report.redact();

        assert_eq!(
            report.sources[0].detail.as_deref(),
            Some(r"<user>\AppData\Local\Arca\Logs")
        );
        assert_eq!(report.sources[1].detail, None);
        assert_eq!(report.jobs[0].target, "<user>/.scoop/apps/git/current");
        assert_eq!(
            report.notes,
            vec![
                r"<user>\AppData\Roaming\Arca".to_owned(),
                "<user>/Library/Logs/Arca".to_owned(),
                "/opt/arca/share".to_owned(),
            ]
        );
        // Non-path fields are preserved verbatim.
        assert_eq!(report.app_version, "1.2.3");
        assert_eq!(report.os, "Windows 923");
        assert_eq!(report.sources[0].state, r"C:\Users\state-user\state");
        assert_eq!(
            report.sources[0].version.as_deref(),
            Some("/home/version-user/version")
        );
        assert_eq!(
            report.metrics,
            vec![(r"C:\Users\metric-user\metric".to_owned(), 7)]
        );
        assert_eq!(report.jobs[0].state, "qi");

        let rendered = report.render();
        assert!(!rendered.contains(r"C:\Users\alice"));
        assert!(!rendered.contains("/home/bob"));
        assert!(!rendered.contains("/Users/dave"));
        assert!(!rendered.contains(r"C:\Users\carol"));
    }
}
