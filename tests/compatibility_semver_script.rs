use std::path::PathBuf;
use std::process::{Command, Output};

fn fixture(name: &str) -> PathBuf {
    PathBuf::from(env!("CARGO_MANIFEST_DIR"))
        .join("tests/compatibility/semver-fixtures")
        .join(name)
}

fn compare(output: &str, allowlist: &str) -> Output {
    Command::new("bash")
        .arg(PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("scripts/check-semver.sh"))
        .arg("--compare")
        .arg(fixture(output))
        .arg(fixture(allowlist))
        .output()
        .unwrap()
}

fn stderr(output: &Output) -> String {
    String::from_utf8_lossy(&output.stderr).into_owned()
}

#[test]
fn zero_records_match_an_empty_allowlist() {
    assert!(compare("zero.out", "empty.allowlist").status.success());
}

#[test]
fn expected_record_matches_exactly() {
    assert!(
        compare("expected.out", "expected.allowlist")
            .status
            .success()
    );
}

#[test]
fn non_exhaustive_enum_record_matches_exactly() {
    assert!(
        compare("non-exhaustive-enum.out", "non-exhaustive-enum.allowlist")
            .status
            .success()
    );
}

#[test]
fn duplicate_tool_records_are_one_canonical_identity() {
    assert!(
        compare("duplicate-output.out", "expected.allowlist")
            .status
            .success()
    );
}

#[test]
fn malformed_tool_records_fail_closed() {
    let output = compare("malformed.out", "empty.allowlist");
    assert!(!output.status.success());
    assert!(stderr(&output).contains("output was malformed"));
}

#[test]
fn approved_record_followed_by_tool_failure_fails_closed() {
    let output = compare("aborted.out", "expected.allowlist");
    assert!(!output.status.success());
    assert!(stderr(&output).contains("output was malformed"));
}

#[test]
fn missing_approved_records_fail() {
    let output = compare("expected.out", "missing.allowlist");
    assert!(!output.status.success());
    assert!(stderr(&output).contains("missing approved record"));
}

#[test]
fn unexpected_records_fail() {
    let output = compare("expected.out", "empty.allowlist");
    assert!(!output.status.success());
    assert!(stderr(&output).contains("unexpected semver record"));
}

#[test]
fn duplicate_approved_records_fail() {
    let output = compare("expected.out", "duplicate.allowlist");
    assert!(!output.status.success());
    assert!(stderr(&output).contains("duplicate approved record"));
}

#[test]
fn trait_method_marked_deprecated_records_match_exactly() {
    assert!(
        compare(
            "trait-method-marked-deprecated.out",
            "trait-method-marked-deprecated.allowlist",
        )
        .status
        .success()
    );
}

#[test]
fn trait_method_marked_deprecated_unexpected_record_fails() {
    let output = compare("trait-method-marked-deprecated.out", "empty.allowlist");
    assert!(!output.status.success());
    assert!(stderr(&output).contains("unexpected semver record"));
}

struct TempFileGuard(PathBuf);

impl Drop for TempFileGuard {
    fn drop(&mut self) {
        let _ = std::fs::remove_file(&self.0);
    }
}

#[test]
fn trait_method_marked_deprecated_malformed_record_fails_closed() {
    let output = compare(
        "trait-method-marked-deprecated-malformed.out",
        "trait-method-marked-deprecated.allowlist",
    );
    assert!(!output.status.success());
    assert!(stderr(&output).contains("output was malformed"));

    let malformed_records = [
        (
            "whitespace_only_path",
            "method rewrite_nodes in trait sigil_stitch::lang::RendererLang in  :136",
        ),
        (
            "leading_padded_path",
            "method rewrite_nodes in trait sigil_stitch::lang::RendererLang in  /tmp/a.rs:136",
        ),
        (
            "trailing_padded_path",
            "method rewrite_nodes in trait sigil_stitch::lang::RendererLang in /tmp/a.rs :136",
        ),
        (
            "multi_colon_clause",
            "method rewrite_nodes in trait sigil_stitch::lang::RendererLang in /tmp/a.rs:10, also /tmp/b.rs:20",
        ),
        (
            "zero_line_number",
            "method rewrite_nodes in trait sigil_stitch::lang::RendererLang in /tmp/a.rs:0",
        ),
        (
            "leading_zero_line",
            "method rewrite_nodes in trait sigil_stitch::lang::RendererLang in /tmp/a.rs:01",
        ),
        (
            "trailing_space",
            "method rewrite_nodes in trait sigil_stitch::lang::RendererLang in /tmp/a.rs:136 ",
        ),
        (
            "malformed_trait_path",
            "method rewrite_nodes in trait sigil_stitch::lang:: in /tmp/a.rs:136",
        ),
        (
            "single_segment_trait",
            "method rewrite_nodes in trait RendererLang in /tmp/a.rs:136",
        ),
        (
            "tab_in_path",
            "method rewrite_nodes in trait sigil_stitch::lang::RendererLang in /tmp/a\tb.rs:136",
        ),
        (
            "trailing_slash_path",
            "method rewrite_nodes in trait sigil_stitch::lang::RendererLang in /tmp/dir/:136",
        ),
        (
            "windows_double_slash_only",
            r"method rewrite_nodes in trait sigil_stitch::lang::RendererLang in C:\\:136",
        ),
    ];

    for (label, record) in malformed_records {
        let temp_file = TempFileGuard(std::env::temp_dir().join(format!(
            "sigil_stitch_semver_{label}_{}.out",
            std::process::id()
        )));
        let content = format!(
            "    Checking sigil-stitch v0.7.7 -> v0.7.8 (assume patch change)\n\n\
             --- failure trait_method_marked_deprecated: trait method #[deprecated] added ---\n\n\
             Failed in:\n  {record}\n\n\
                  Summary semver requires new minor version: 0 major and 1 minor checks failed\n\
                 Finished [   1.000s] sigil-stitch\n"
        );
        std::fs::write(&temp_file.0, content).unwrap();
        let output = Command::new("bash")
            .arg(PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("scripts/check-semver.sh"))
            .arg("--compare")
            .arg(&temp_file.0)
            .arg(fixture("trait-method-marked-deprecated.allowlist"))
            .output()
            .unwrap();
        assert!(
            !output.status.success(),
            "expected malformed failure for {label} ({record})"
        );
        let err = stderr(&output);
        assert!(
            err.contains("unrecognized Failed in record:") && err.contains("output was malformed"),
            "expected unrecognized-record malformed diagnostic for {label}, got: {err}"
        );
    }

    // Valid paths with internal spaces or a Windows drive prefix must parse and match.
    for (label, path) in [
        ("spaced_path", "/tmp/my repo/src/lang/mod.rs:136"),
        ("windows_path", r"C:\my repo\src\lang\mod.rs:136"),
    ] {
        let valid_file = TempFileGuard(std::env::temp_dir().join(format!(
            "sigil_stitch_semver_{label}_{}.out",
            std::process::id()
        )));
        let valid_content = format!(
            "    Checking sigil-stitch v0.7.7 -> v0.7.8 (assume patch change)\n\n\
             --- failure trait_method_marked_deprecated: trait method #[deprecated] added ---\n\n\
             Failed in:\n\
             \x20\x20method rewrite_nodes in trait sigil_stitch::lang::RendererLang in {path}\n\
             \x20\x20method rewrite_nodes in trait sigil_stitch::prelude::RendererLang in {path}\n\n\
             \x20    Summary semver requires new minor version: 0 major and 1 minor checks failed\n\
             \x20   Finished [   1.000s] sigil-stitch\n"
        );
        std::fs::write(&valid_file.0, valid_content).unwrap();
        let valid_output = Command::new("bash")
            .arg(PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("scripts/check-semver.sh"))
            .arg("--compare")
            .arg(&valid_file.0)
            .arg(fixture("trait-method-marked-deprecated.allowlist"))
            .output()
            .unwrap();
        assert!(
            valid_output.status.success(),
            "expected {label} ({path}) to pass, got stderr: {}",
            stderr(&valid_output)
        );
    }
}
