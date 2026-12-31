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

#[test]
fn breaking_release_record_formats_match_and_fail_closed() {
    let valid_out = TempFileGuard(std::env::temp_dir().join(format!(
        "sigil_stitch_semver_08_valid_{}.out",
        std::process::id()
    )));
    let valid_allowlist = TempFileGuard(std::env::temp_dir().join(format!(
        "sigil_stitch_semver_08_valid_{}.allowlist",
        std::process::id()
    )));
    let out_content = concat!(
        "    Checking sigil-stitch v0.7.9 -> v0.7.9 (assume minor change)\n\n",
        "--- failure constructible_struct_adds_private_field: struct no longer constructible ---\n\n",
        "Failed in:\n",
        "  field TypeScript.quote in /tmp/repo/src/lang/typescript.rs:18\n\n",
        "--- failure enum_missing: pub enum removed or renamed ---\n\n",
        "Failed in:\n",
        "  enum sigil_stitch::lang::config::QuoteStyle, previously in file /tmp/repo/src/lang/config.rs:29\n\n",
        "--- failure enum_no_repr_variant_discriminant_changed: discriminant changed ---\n\n",
        "Failed in:\n",
        "  variant SigilStitchError::EmptyName 1 -> 0 in /tmp/repo/src/error.rs:127\n\n",
        "--- failure enum_struct_variant_field_added: field added ---\n\n",
        "Failed in:\n",
        "  field operation of variant SigilStitchError::Io in /tmp/repo/src/error.rs:187\n\n",
        "--- failure enum_struct_variant_field_missing: field removed ---\n\n",
        "Failed in:\n",
        "  field context of variant SigilStitchError::Render, previously in file /tmp/repo/src/error.rs:123\n\n",
        "--- failure enum_variant_missing: variant removed ---\n\n",
        "Failed in:\n",
        "  variant CodeNode::BlockOpen, previously in file /tmp/repo/src/code_node.rs:473\n\n",
        "--- failure function_missing: pub fn removed ---\n\n",
        "Failed in:\n",
        "  function sigil_stitch::spec::where_spec::render_type_params, previously in file /tmp/repo/src/spec/where_spec.rs:638\n\n",
        "--- failure module_missing: pub mod removed ---\n\n",
        "Failed in:\n",
        "  mod sigil_stitch::lang::config, previously in file /tmp/repo/src/lang/config.rs:1\n\n",
        "--- failure struct_missing: pub struct removed ---\n\n",
        "Failed in:\n",
        "  struct sigil_stitch::lang::config::BlockSyntaxConfig, previously in file /tmp/repo/src/lang/config.rs:214\n\n",
        "--- failure struct_pub_field_missing: pub field removed ---\n\n",
        "Failed in:\n",
        "  field quote_style of struct Python, previously in file /tmp/repo/src/lang/python.rs:74\n\n",
        "     Summary semver requires new major version: 10 major and 0 minor checks failed\n",
        "    Finished [   1.000s] sigil-stitch\n",
    );
    let allowlist_content = concat!(
        "sigil-stitch|constructible_struct_adds_private_field|TypeScript::quote\n",
        "sigil-stitch|enum_missing|sigil_stitch::lang::config::QuoteStyle\n",
        "sigil-stitch|enum_no_repr_variant_discriminant_changed|SigilStitchError::EmptyName\n",
        "sigil-stitch|enum_struct_variant_field_added|SigilStitchError::Io::operation\n",
        "sigil-stitch|enum_struct_variant_field_missing|SigilStitchError::Render::context\n",
        "sigil-stitch|enum_variant_missing|CodeNode::BlockOpen\n",
        "sigil-stitch|function_missing|sigil_stitch::spec::where_spec::render_type_params\n",
        "sigil-stitch|module_missing|sigil_stitch::lang::config\n",
        "sigil-stitch|struct_missing|sigil_stitch::lang::config::BlockSyntaxConfig\n",
        "sigil-stitch|struct_pub_field_missing|Python::quote_style\n",
    );
    std::fs::write(&valid_out.0, out_content).unwrap();
    std::fs::write(&valid_allowlist.0, allowlist_content).unwrap();

    let output = Command::new("bash")
        .arg(PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("scripts/check-semver.sh"))
        .arg("--compare")
        .arg(&valid_out.0)
        .arg(&valid_allowlist.0)
        .output()
        .unwrap();
    assert!(
        output.status.success(),
        "expected breaking-release record set to pass, got stderr: {}",
        stderr(&output)
    );

    // Malformed locations or malformed field/variant records must fail closed.
    for (label, lint, record) in [
        (
            "private_field_bad_line",
            "constructible_struct_adds_private_field",
            "field TypeScript.quote in /tmp/repo/src/lang/typescript.rs:0",
        ),
        (
            "struct_missing_no_location",
            "struct_missing",
            "struct sigil_stitch::lang::config::BlockSyntaxConfig",
        ),
        (
            "discriminant_non_numeric",
            "enum_no_repr_variant_discriminant_changed",
            "variant SigilStitchError::EmptyName one -> zero in /tmp/repo/src/error.rs:127",
        ),
        (
            "struct_field_missing_extra_clause",
            "struct_pub_field_missing",
            "field quote_style of struct Python, previously in file /tmp/repo/src/lang/python.rs:74, extra",
        ),
    ] {
        let bad_out = TempFileGuard(std::env::temp_dir().join(format!(
            "sigil_stitch_semver_08_bad_{label}_{}.out",
            std::process::id()
        )));
        let content = format!(
            "    Checking sigil-stitch v0.7.9 -> v0.7.9 (assume minor change)\n\n\
             --- failure {lint}: synthetic malformed check ---\n\n\
             Failed in:\n  {record}\n\n\
                  Summary semver requires new major version: 1 major and 0 minor checks failed\n\
                 Finished [   1.000s] sigil-stitch\n"
        );
        std::fs::write(&bad_out.0, content).unwrap();
        let bad_result = Command::new("bash")
            .arg(PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("scripts/check-semver.sh"))
            .arg("--compare")
            .arg(&bad_out.0)
            .arg(&valid_allowlist.0)
            .output()
            .unwrap();
        assert!(
            !bad_result.status.success(),
            "expected malformed failure for {label}"
        );
        let err = stderr(&bad_result);
        assert!(
            err.contains("unrecognized Failed in record:") && err.contains("output was malformed"),
            "expected malformed diagnostic for {label}, got: {err}"
        );
    }
}
