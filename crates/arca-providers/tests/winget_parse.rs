use arca_core::{
    InstallScope, PackageId, PackageProvider, PackageRef, ProviderError, ProviderKind,
    ProviderResult, SourceId,
};
use arca_providers::{CommandOutput, CommandRequest, CommandRunner, WingetProvider};

const NO_MATCH_HRESULT: i32 = 0x8A15_0014u32 as i32;
const TRANSIENT_HRESULT: i32 = 0x8A15_0002u32 as i32;
const EMPTY_SEARCH: &str = "No package found matching input criteria.\r\n";
const EMPTY_INSTALLED: &str = "No installed package found matching input criteria.\r\n";
const NO_UPDATES: &str = "No applicable update found\r\n";

const SEARCH_TABLE: &str = include_str!("fixtures/winget/parse-search.txt");
const LIST_TABLE: &str = include_str!("fixtures/winget/parse-list.txt");
const UPGRADE_TABLE: &str = include_str!("fixtures/winget/parse-upgrade.txt");

const SHOW_MULTISPACE: &str = concat!(
    "Found Visual   Studio  Code [Microsoft.VisualStudioCode]\r\n",
    "Version: 1.100.0\r\n",
    "Publisher: Microsoft  Corporation\r\n",
    "Description:\r\n",
    "  A  fast   editor   with  repeated   spaces.\r\n",
    "  Second  line  keeps   gaps.\r\n",
    "Homepage: https://example.test/\r\n",
    "License: MIT\r\n",
);

const SHOW_INLINE_DESCRIPTION: &str = concat!(
    "Found Git [Git.Git]\r\n",
    "Version: 2.56.1.2\r\n",
    "Description: Inline  start\r\n",
    "  Continued  with   spaces\r\n",
);

const INVALID_ID_TABLE: &str = concat!(
    "Name    Id        Version\r\n",
    "-------------------------\r\n",
    "App     Bad Id    1.0\r\n",
);

#[derive(Debug)]
struct StubRunner {
    output: CommandOutput,
}

impl StubRunner {
    fn new(code: Option<i32>, stdout: &str, stderr: &str) -> Self {
        Self {
            output: CommandOutput {
                code,
                stdout: stdout.to_owned(),
                stderr: stderr.to_owned(),
            },
        }
    }
}

impl CommandRunner for StubRunner {
    fn run(&self, _request: &CommandRequest) -> ProviderResult<CommandOutput> {
        Ok(self.output.clone())
    }
}

fn provider(code: Option<i32>, stdout: &str, stderr: &str) -> WingetProvider<StubRunner> {
    WingetProvider::new(StubRunner::new(code, stdout, stderr))
}

fn provider_ok(stdout: &str) -> WingetProvider<StubRunner> {
    provider(Some(0), stdout, "")
}

fn winget_ref(id: &str) -> PackageRef {
    PackageRef::new(
        ProviderKind::Winget,
        SourceId::new("winget").expect("test source id is valid"),
        PackageId::new(id).expect("test package id is valid"),
    )
}

fn expect_error<T>(result: ProviderResult<T>, context: &str) -> ProviderError {
    match result {
        Err(error) => error,
        Ok(_) => panic!("{context} unexpectedly succeeded"),
    }
}

fn assert_refused(error: ProviderError, diagnostic: &str) {
    match error {
        ProviderError::OperationFailed { reason } => {
            assert!(
                reason.contains("exited with"),
                "reason lacks the exit status: {reason}"
            );
            assert!(
                reason.contains(diagnostic.trim()),
                "reason lacks the diagnostic: {reason}"
            );
        }
        other => panic!("expected OperationFailed, got {other:?}"),
    }
}

fn assert_unavailable(error: ProviderError, diagnostic: &str) {
    match error {
        ProviderError::Unavailable { reason } => {
            assert!(
                reason.contains("exited with"),
                "reason lacks the exit status: {reason}"
            );
            assert!(
                reason.contains(diagnostic.trim()),
                "reason lacks the diagnostic: {reason}"
            );
        }
        other => panic!("expected Unavailable, got {other:?}"),
    }
}

#[test]
fn a_mutation_for_another_source_is_refused_before_any_process_runs() {
    let community = provider_ok("");
    // A mapping may declare the provider and the source independently, so a
    // ref pairing them wrongly must not reach the community adapter's argv.
    let foreign_sources = [
        PackageRef::new(
            ProviderKind::Winget,
            SourceId::new("msstore").expect("test source id is valid"),
            PackageId::new("9NBLGGH4NNS1").expect("test package id is valid"),
        ),
        PackageRef::new(
            ProviderKind::Scoop,
            SourceId::new("winget").expect("test source id is valid"),
            PackageId::new("Git.Git").expect("test package id is valid"),
        ),
    ];
    for package in foreign_sources {
        let error = community
            .install(&package, None, InstallScope::Unknown)
            .expect_err("a foreign ref must be refused");
        assert!(
            matches!(error, ProviderError::Unsupported { .. }),
            "unexpected error: {error:?}"
        );
        let error = community
            .uninstall(&package, InstallScope::Unknown)
            .expect_err("a foreign ref must be refused");
        assert!(
            matches!(error, ProviderError::Unsupported { .. }),
            "unexpected error: {error:?}"
        );
    }
}

#[test]
fn search_preserves_exact_identities_with_wide_names_multiple_spaces_and_truncation() {
    let apps = provider_ok(SEARCH_TABLE)
        .search("app", 10)
        .expect("search table parses");
    assert_eq!(apps.len(), 5);

    assert_eq!(apps[0].display_name(), "微信读书  专业版");
    assert_eq!(apps[0].refs()[0].id.as_str(), "Tencent.WeChatRead");
    assert_eq!(apps[0].version(), Some("8.2.0"));
    assert_eq!(apps[0].refs()[0].provider, ProviderKind::Winget);
    assert_eq!(apps[0].refs()[0].source.as_str(), "winget");

    assert_eq!(apps[1].display_name(), "Visual  Studio  Code  Insiders");
    assert_eq!(
        apps[1].refs()[0].id.as_str(),
        "Microsoft.VisualStudioCode.Insiders"
    );
    assert_eq!(apps[1].version(), Some("1.100.0"));

    assert_eq!(apps[2].display_name(), "Truncated  App  Name");
    assert_eq!(apps[2].refs()[0].id.as_str(), "Contoso.TruncatedApp");
    assert_eq!(apps[2].version(), None);

    assert_eq!(apps[3].display_name(), "Truncated  Version");
    assert_eq!(apps[3].refs()[0].id.as_str(), "Contoso.OldVersion");
    assert_eq!(apps[3].version(), None);

    assert_eq!(apps[4].display_name(), "Git");
    assert_eq!(apps[4].refs()[0].id.as_str(), "Git.Git");
    assert_eq!(apps[4].version(), Some("2.56.1.2"));
}

#[test]
fn search_limit_counts_usable_rows_after_truncated_rows_are_skipped() {
    let apps = provider_ok(SEARCH_TABLE)
        .search("app", 3)
        .expect("limited search parses");
    assert_eq!(apps.len(), 3);
    assert_eq!(apps[0].refs()[0].id.as_str(), "Tencent.WeChatRead");
    assert_eq!(
        apps[1].refs()[0].id.as_str(),
        "Microsoft.VisualStudioCode.Insiders"
    );
    assert_eq!(apps[2].refs()[0].id.as_str(), "Contoso.TruncatedApp");
}

#[test]
fn inventory_keeps_exact_rows_and_skips_truncated_or_foreign_rows() {
    let installed = provider_ok(LIST_TABLE)
        .installed()
        .expect("inventory table parses");
    assert_eq!(installed.len(), 3);

    assert_eq!(installed[0].package.id.as_str(), "Tencent.WeChatRead");
    assert_eq!(installed[0].installed_version, "8.2.0");
    assert_eq!(installed[0].package.provider, ProviderKind::Winget);
    assert_eq!(installed[0].package.source.as_str(), "winget");

    assert_eq!(
        installed[1].package.id.as_str(),
        "Microsoft.VisualStudioCode"
    );
    assert_eq!(installed[1].installed_version, "1.100.0");

    assert_eq!(installed[2].package.id.as_str(), "7zip.7zip");
    assert_eq!(installed[2].installed_version, "26.03");
}

#[test]
fn upgrades_keep_exact_rows_and_skip_truncated_or_foreign_rows() {
    let updates = provider_ok(UPGRADE_TABLE)
        .updates()
        .expect("upgrade table parses");
    assert_eq!(updates.len(), 2);

    assert_eq!(
        updates[0].instance.package.id.as_str(),
        "Tencent.WeChatRead"
    );
    assert_eq!(updates[0].instance.installed_version, "8.2.0");
    assert_eq!(updates[0].available_version, "8.3.0");
    assert_eq!(updates[0].instance.package.provider, ProviderKind::Winget);

    assert_eq!(
        updates[1].instance.package.id.as_str(),
        "Microsoft.VisualStudioCode"
    );
    assert_eq!(updates[1].instance.installed_version, "1.100.0");
    assert_eq!(updates[1].available_version, "1.101.0");
}

#[test]
fn details_preserve_repeated_spaces_in_names_and_descriptions() {
    let package = winget_ref("Microsoft.VisualStudioCode");
    let details = provider_ok(SHOW_MULTISPACE)
        .details(&package)
        .expect("details parse");

    assert_eq!(details.name, "Visual   Studio  Code");
    assert_eq!(details.version.as_deref(), Some("1.100.0"));
    assert_eq!(details.publisher.as_deref(), Some("Microsoft  Corporation"));
    assert_eq!(
        details.description.as_deref(),
        Some("A  fast   editor   with  repeated   spaces.\nSecond  line  keeps   gaps.")
    );
    assert_eq!(details.homepage.as_deref(), Some("https://example.test/"));
    assert_eq!(details.license.as_deref(), Some("MIT"));
    assert_eq!(details.installer_sha256, None);
    assert_eq!(details.store_product_id, None);
}

#[test]
fn details_join_inline_values_and_continuations_without_a_leading_break() {
    let details = provider_ok(SHOW_INLINE_DESCRIPTION)
        .details(&winget_ref("Git.Git"))
        .expect("details parse");
    assert_eq!(
        details.description.as_deref(),
        Some("Inline  start\nContinued  with   spaces")
    );
}

#[test]
fn installed_treats_empty_marker_and_hex_no_match_as_empty() {
    for (code, stdout, stderr) in [
        (Some(0), EMPTY_INSTALLED, ""),
        (Some(0), "", EMPTY_INSTALLED),
        (Some(NO_MATCH_HRESULT), "", ""),
        (Some(NO_MATCH_HRESULT), "", EMPTY_INSTALLED),
    ] {
        let installed = provider(code, stdout, stderr)
            .installed()
            .expect("empty inventory");
        assert!(
            installed.is_empty(),
            "code={code:?} stdout={stdout:?} stderr={stderr:?}"
        );
    }
}

#[test]
fn search_accepts_empty_marker_on_either_stream_and_hex_no_match() {
    for (code, stdout, stderr) in [
        (Some(0), EMPTY_SEARCH, ""),
        (Some(0), "", EMPTY_SEARCH),
        (Some(NO_MATCH_HRESULT), "", ""),
        (Some(NO_MATCH_HRESULT), "", EMPTY_SEARCH),
    ] {
        let apps = provider(code, stdout, stderr)
            .search("nothing", 10)
            .expect("empty search");
        assert!(
            apps.is_empty(),
            "code={code:?} stdout={stdout:?} stderr={stderr:?}"
        );
    }
}

#[test]
fn details_maps_empty_marker_and_hex_no_match_to_not_found() {
    let package = winget_ref("Git.Git");
    for (code, stdout, stderr) in [
        (Some(0), EMPTY_SEARCH, ""),
        (Some(0), "", EMPTY_SEARCH),
        (Some(NO_MATCH_HRESULT), "", ""),
        (Some(NO_MATCH_HRESULT), "", EMPTY_SEARCH),
    ] {
        let result = provider(code, stdout, stderr).details(&package);
        assert_eq!(
            result,
            Err(ProviderError::NotFound),
            "code={code:?} stdout={stdout:?} stderr={stderr:?}"
        );
    }
}

#[test]
fn updates_accept_empty_markers_on_either_stream_and_hex_no_match() {
    for marker in [EMPTY_INSTALLED, NO_UPDATES] {
        for (code, stdout, stderr) in [
            (Some(0), marker, ""),
            (Some(0), "", marker),
            (Some(NO_MATCH_HRESULT), "", ""),
        ] {
            let updates = provider(code, stdout, stderr)
                .updates()
                .expect("empty updates");
            assert!(
                updates.is_empty(),
                "marker={marker:?} code={code:?} stdout={stdout:?} stderr={stderr:?}"
            );
        }
    }
}

#[test]
fn mutations_map_no_match_markers_on_stderr_and_hex_code_to_not_found() {
    let package = winget_ref("Git.Git");
    for (code, stderr) in [
        (Some(1), "No package found matching input criteria.\r\n"),
        (
            Some(1),
            "No installed package found matching input criteria.\r\n",
        ),
        (Some(NO_MATCH_HRESULT), ""),
        (
            Some(NO_MATCH_HRESULT),
            "No package found matching input criteria.\r\n",
        ),
    ] {
        let install = provider(code, "", stderr);
        assert_eq!(
            install.install(&package, None, InstallScope::Unknown),
            Err(ProviderError::NotFound),
            "code={code:?} stderr={stderr:?}"
        );

        let update = provider(code, "", stderr);
        assert_eq!(
            update.update(&package, None, InstallScope::Unknown),
            Err(ProviderError::NotFound),
            "code={code:?} stderr={stderr:?}"
        );
    }
}

#[test]
fn unexpected_hex_exit_code_is_a_typed_unavailable_error() {
    let diagnostic = "The source server is currently rejecting requests.\r\n";

    let error = expect_error(
        provider(Some(TRANSIENT_HRESULT), "", diagnostic).search("git", 5),
        "search with transient failure",
    );
    assert_unavailable(error, diagnostic);

    let error = expect_error(
        provider(Some(TRANSIENT_HRESULT), "", diagnostic).installed(),
        "installed with transient failure",
    );
    assert_unavailable(error, diagnostic);

    let error = expect_error(
        provider(Some(TRANSIENT_HRESULT), "", diagnostic).updates(),
        "updates with transient failure",
    );
    assert_unavailable(error, diagnostic);

    let package = winget_ref("Git.Git");
    let error = expect_error(
        provider(Some(TRANSIENT_HRESULT), "", diagnostic).details(&package),
        "details with transient failure",
    );
    assert_unavailable(error, diagnostic);

    let error = expect_error(
        provider(Some(TRANSIENT_HRESULT), "", diagnostic).install(
            &package,
            None,
            InstallScope::Unknown,
        ),
        "install with transient failure",
    );
    assert_refused(error, diagnostic);
}

#[test]
fn malformed_outputs_return_typed_errors_without_panicking() {
    let package = winget_ref("Git.Git");
    for input in [
        "",
        "\r\n",
        "garbage\r\n",
        "------------------------\r\n",
        "Name\r\n----\r\n",
    ] {
        let error = expect_error(provider_ok(input).search("git", 5), "malformed search");
        assert!(
            matches!(&error, ProviderError::InvalidOutput { .. }),
            "search accepted malformed input {input:?}: {error:?}"
        );

        let error = expect_error(provider_ok(input).installed(), "malformed inventory");
        assert!(
            matches!(&error, ProviderError::InvalidOutput { .. }),
            "inventory accepted malformed input {input:?}: {error:?}"
        );

        let error = expect_error(provider_ok(input).updates(), "malformed upgrades");
        assert!(
            matches!(&error, ProviderError::InvalidOutput { .. }),
            "upgrades accepted malformed input {input:?}: {error:?}"
        );

        let error = expect_error(provider_ok(input).details(&package), "malformed details");
        assert!(
            matches!(&error, ProviderError::InvalidOutput { .. }),
            "details accepted malformed input {input:?}: {error:?}"
        );
    }
}

#[test]
fn header_only_tables_are_empty_results() {
    for input in [
        "Name Id Version\r\n",
        "Name Id Version\r\n----------------\r\n",
        "Name Id Version\r\n----------------\r\n   \r\n",
    ] {
        let apps = provider_ok(input)
            .search("git", 5)
            .expect("header-only search is empty");
        assert!(apps.is_empty(), "input={input:?}");
    }

    for input in [
        "Name Id Version Available Source\r\n",
        "Name Id Version Available Source\r\n--------------------------------\r\n",
    ] {
        let installed = provider_ok(input)
            .installed()
            .expect("header-only inventory is empty");
        assert!(installed.is_empty(), "input={input:?}");

        let updates = provider_ok(input)
            .updates()
            .expect("header-only upgrades are empty");
        assert!(updates.is_empty(), "input={input:?}");
    }
}

#[test]
fn malformed_rows_never_panic_and_only_return_typed_errors() {
    for input in [
        "Name Id Version\r\n----------------\r\n…\r\n",
        "Name Id Version\r\n----------------\r\n   \r\n",
        "Name Id Version\r\n----------------\r\nName Id Version\r\n",
        "Name Id Version\r\n----------------\r\nA\r\n",
        "Name Id Version\r\n----------------\r\n微信  测试  Id\r\n",
        "Name Id Version\r\n----------------\r\nA\u{200b}  B\u{200b}  1.0\r\n",
    ] {
        let result = provider_ok(input).search("git", 5);
        if let Err(error) = &result {
            assert!(
                matches!(error, ProviderError::InvalidOutput { .. }),
                "unexpected error for {input:?}: {error:?}"
            );
        }
    }

    let error = expect_error(
        provider_ok(INVALID_ID_TABLE).search("git", 5),
        "invalid package id",
    );
    assert!(
        matches!(&error, ProviderError::InvalidOutput { .. }),
        "expected InvalidOutput, got {error:?}"
    );
}

#[test]
fn malformed_details_return_typed_invalid_output_errors() {
    let package = winget_ref("Git.Git");
    for input in [
        "Found\r\n",
        "Found  [Git.Git]\r\n",
        "Found Git []\r\n",
        "Found Git [Git.Git\r\n",
        "Found Other.App [Other.App]\r\n",
        "Found Git [Git.Git]\r\n  orphan continuation\r\n",
        "Found Git [Git.Git]\r\nVersion: 2.0\r\nUnexpected line\r\n",
    ] {
        let error = expect_error(provider_ok(input).details(&package), "malformed details");
        assert!(
            matches!(&error, ProviderError::InvalidOutput { .. }),
            "details accepted malformed input {input:?}: {error:?}"
        );
    }
}

#[test]
fn an_elevated_user_scope_refusal_is_reported_as_permission_denied() {
    let diagnostic = "The requested operation is not permitted from an administrator context on packages installed within the user scope.\r\n";
    let package = winget_ref("jqlang.jq");

    let error = expect_error(
        provider(Some(-1978335187), "", diagnostic).install(&package, None, InstallScope::Unknown),
        "install refused from an elevated context",
    );
    match error {
        ProviderError::PermissionDenied { reason } => {
            assert!(reason.contains("administrator context"), "{reason}");
            assert!(
                reason.contains("without administrator rights"),
                "the reason must carry the remedy: {reason}"
            );
        }
        other => panic!("expected PermissionDenied, got {other:?}"),
    }
}
