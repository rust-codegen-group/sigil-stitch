//! Shared pinned `shfmt v3.15.0` oracle helper for Bash and Zsh compatibility suites.

use std::io::Write;
use std::process::{Command, Stdio};
use std::sync::Once;

use sigil_stitch::spec::file_spec::FileSpec;

/// Default render widths verified across Bash and Zsh `shfmt` suites.
pub const SHFMT_WIDTHS: [usize; 4] = [40, 60, 80, 100];

/// Shell dialect passed to `shfmt -ln <dialect>`.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ShfmtDialect {
    Bash,
    Zsh,
}

impl ShfmtDialect {
    const fn cli_flag(self) -> &'static str {
        match self {
            Self::Bash => "bash",
            Self::Zsh => "zsh",
        }
    }
}

fn shfmt_bin() -> String {
    std::env::var("SIGIL_SHFMT_BIN").unwrap_or_else(|_| "shfmt".to_owned())
}

fn shfmt_indent_arg(indent: &str) -> String {
    if indent == "\t" {
        "0".to_owned()
    } else {
        indent.len().max(1).to_string()
    }
}

/// Check that `source` is an exact `shfmt v3.15.0` fixed point for `dialect`
/// and `indent`, returning a diagnostic error message when `shfmt` rejects or
/// reformats the input.
pub fn check_shfmt_fixed_point(
    source: &str,
    label: &str,
    dialect: ShfmtDialect,
    width: usize,
    indent: &str,
) -> Result<(), String> {
    static CHECK_VERSION: Once = Once::new();
    let bin = shfmt_bin();
    CHECK_VERSION.call_once(|| {
        let output = Command::new(&bin)
            .arg("--version")
            .output()
            .expect("the pinned shfmt v3.15.0 oracle must be installed");
        assert!(
            output.status.success(),
            "shfmt --version failed: {output:?}"
        );
        let version = String::from_utf8_lossy(&output.stdout);
        assert_eq!(
            version.trim(),
            "v3.15.0",
            "unexpected shfmt oracle version; run scripts/check-shfmt-shell.sh"
        );
    });

    let indent_flag = shfmt_indent_arg(indent);
    let mut child = Command::new(&bin)
        .args(["-ln", dialect.cli_flag(), "-i", &indent_flag])
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()
        .expect("the pinned shfmt oracle must be runnable");

    child
        .stdin
        .take()
        .expect("stdin piped")
        .write_all(source.as_bytes())
        .expect("write shell source to shfmt stdin");

    let output = child.wait_with_output().expect("wait on shfmt");
    let stderr = String::from_utf8_lossy(&output.stderr);
    let stdout = String::from_utf8_lossy(&output.stdout);
    if !output.status.success() || !stderr.is_empty() {
        return Err(format!(
            "shfmt ({}) failed on {label} at width {width} (indent={indent:?}, status={:?}):\nstderr:\n{stderr}\ninput:\n{source}",
            dialect.cli_flag(),
            output.status
        ));
    }
    if stdout != source {
        return Err(format!(
            "shfmt ({}) changed {label} at width {width} (indent={indent:?}):\n--- expected (generated) ---\n{source}\n--- shfmt output ---\n{stdout}",
            dialect.cli_flag()
        ));
    }
    Ok(())
}

/// Assert that `file` renders to an exact `shfmt v3.15.0` fixed point across
/// all `SHFMT_WIDTHS`.
pub fn assert_shfmt_file(file: &FileSpec, label: &str, dialect: ShfmtDialect, indent: &str) {
    for &width in &SHFMT_WIDTHS {
        let rendered = file.render(width).unwrap();
        if let Err(message) = check_shfmt_fixed_point(&rendered, label, dialect, width, indent) {
            panic!("{message}");
        }
    }
}
