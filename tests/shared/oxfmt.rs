//! Shared pinned Oxfmt 0.85.0 oracle helper for ECMAScript compatibility suites.

use std::path::{Path, PathBuf};
use std::process::Command;
use std::sync::Once;
use std::sync::atomic::{AtomicUsize, Ordering};

use sigil_stitch::lang::RendererLang;
use sigil_stitch::lang::javascript::JavaScript;
use sigil_stitch::lang::typescript::TypeScript;
use sigil_stitch::spec::file_spec::FileSpec;

/// Oxfmt 0.85.0 formatting options derived from an ECMAScript language adapter.
#[derive(Clone, Copy, Debug)]
pub struct OxfmtOptions {
    tab_width: usize,
    use_tabs: bool,
    semi: bool,
    single_quote: bool,
}

impl OxfmtOptions {
    fn from_renderer(lang: &dyn RendererLang, semi: bool) -> Self {
        let indent = lang.indent_unit();
        let use_tabs = indent == "\t";
        let tab_width = if use_tabs { 2 } else { indent.len().max(1) };
        let single_quote = lang.render_string_literal("a").starts_with('\'');
        Self {
            tab_width,
            use_tabs,
            semi,
            single_quote,
        }
    }

    pub fn from_typescript(lang: &TypeScript) -> Self {
        Self::from_renderer(lang, lang.uses_semicolons)
    }

    pub fn from_javascript(lang: &JavaScript) -> Self {
        Self::from_renderer(lang, lang.semicolons)
    }
}

struct TempOxfmtCase {
    dir: PathBuf,
    config_path: PathBuf,
    source_path: PathBuf,
}

impl TempOxfmtCase {
    fn create(source: &str, filename: &str, options: OxfmtOptions, width: usize) -> Self {
        static NEXT_ID: AtomicUsize = AtomicUsize::new(0);
        let id = NEXT_ID.fetch_add(1, Ordering::Relaxed);
        let dir =
            std::env::temp_dir().join(format!("sigil-stitch-oxfmt-{}-{id}", std::process::id()));
        std::fs::create_dir_all(&dir).expect("create temporary oxfmt directory");
        let file_name = Path::new(filename)
            .file_name()
            .expect("oxfmt fixture filename must have a basename");
        let config_path = dir.join("oxfmtrc.json");
        let source_path = dir.join(file_name);
        let config = serde_json::json!({
            "printWidth": width,
            "tabWidth": options.tab_width,
            "useTabs": options.use_tabs,
            "semi": options.semi,
            "singleQuote": options.single_quote,
            "trailingComma": "all",
        });
        std::fs::write(&config_path, config.to_string()).expect("write temporary oxfmt config");
        std::fs::write(&source_path, source).expect("write temporary ECMAScript source");
        Self {
            dir,
            config_path,
            source_path,
        }
    }
}

impl Drop for TempOxfmtCase {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.dir);
    }
}

fn oxfmt_command() -> Command {
    match std::env::var("SIGIL_STITCH_OXFMT_RUNNER").as_deref() {
        Ok("vpx") => {
            let mut command = Command::new("vpx");
            command.args(["--silent", "oxfmt@0.85.0"]);
            command
        }
        Ok("npx") => {
            let mut command = Command::new("npx");
            command
                .env("NPM_CONFIG_LOGLEVEL", "silent")
                .args(["--quiet", "-y", "oxfmt@0.85.0"]);
            command
        }
        Ok(other) => panic!("unsupported SIGIL_STITCH_OXFMT_RUNNER value: {other:?}"),
        Err(_) => {
            if std::env::var_os("SIGIL_STITCH_OXFMT_NPX").is_some() {
                let mut command = Command::new("npx");
                command.env("NPM_CONFIG_LOGLEVEL", "silent").args([
                    "--quiet",
                    "-y",
                    "oxfmt@0.85.0",
                ]);
                command
            } else {
                Command::new("oxfmt")
            }
        }
    }
}

pub fn assert_oxfmt_fixed_point(source: &str, filename: &str, width: usize, options: OxfmtOptions) {
    static CHECK_VERSION: Once = Once::new();
    CHECK_VERSION.call_once(|| {
        let version = oxfmt_command()
            .arg("--version")
            .output()
            .expect("the pinned Oxfmt 0.85.0 oracle must be installed");
        assert!(
            version.status.success(),
            "oxfmt --version failed: {version:?}"
        );
        let version = String::from_utf8_lossy(&version.stdout);
        assert_eq!(
            version.trim(),
            "Version: 0.85.0",
            "unexpected Oxfmt oracle version; install oxfmt 0.85.0 or set SIGIL_STITCH_OXFMT_RUNNER=vpx|npx"
        );
    });

    // Use file-based `--write` mode rather than `--stdin-filepath` so both
    // the standalone Rust binary (built without the `napi` feature) and the
    // JS-wrapped npm CLI accept the exact same invocation.
    let case = TempOxfmtCase::create(source, filename, options, width);
    let output = oxfmt_command()
        .arg("-c")
        .arg(&case.config_path)
        .args([
            "--disable-nested-config",
            "--no-ignore",
            "--threads=1",
            "--write",
        ])
        .arg(&case.source_path)
        .output()
        .expect("the pinned Oxfmt oracle must be runnable");
    let stderr = String::from_utf8_lossy(&output.stderr);
    let stdout = String::from_utf8_lossy(&output.stdout);
    assert!(
        output.status.success() && stderr.is_empty() && stdout.contains("on 1 files"),
        "oxfmt failed on {filename} at width {width} (status={:?}):\nstdout:\n{stdout}\nstderr:\n{stderr}\ninput:\n{source}",
        output.status
    );
    let formatted =
        std::fs::read_to_string(&case.source_path).expect("read formatted oxfmt output");
    assert_eq!(
        formatted, source,
        "oxfmt changed {filename} at width {width}:\n--- expected (generated) ---\n{source}\n--- oxfmt output ---\n{formatted}"
    );
}

pub fn assert_oxfmt_file(file: &FileSpec, options: OxfmtOptions, widths: &[usize]) {
    for &width in widths {
        let rendered = file.render(width).unwrap();
        assert_oxfmt_fixed_point(&rendered, file.filename(), width, options);
    }
}
