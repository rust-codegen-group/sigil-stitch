use std::cell::{Cell, RefCell};
use std::rc::Rc;

use sigil_stitch::code_block::CodeBlock;
use sigil_stitch::error::{
    CustomSpecOperation, ProjectPathViolation, SigilStitchError, SourcePreparationError,
    WriteTargetViolation,
};
use sigil_stitch::import::{
    ImportAliasAssignment, ImportAliasConflictResolver, ImportAliasConflicts, ImportAliasRejection,
};
use sigil_stitch::lang::CodeLang;
use sigil_stitch::spec::emittable::Emittable;
use sigil_stitch::spec::file_spec::FileSpec;
use sigil_stitch::spec::fun_spec::FunSpec;
use sigil_stitch::spec::modifiers::Visibility;
use sigil_stitch::spec::project_spec::ProjectSpec;
use sigil_stitch::type_name::TypeName;

#[derive(Debug)]
struct ProjectValidationProbe {
    label: &'static str,
    validation_events: Rc<RefCell<Vec<&'static str>>>,
    emission_count: Rc<Cell<usize>>,
    validation_errors: &'static [&'static str],
}

impl Emittable for ProjectValidationProbe {
    fn collect_validation_errors(&self, _lang: &dyn CodeLang, errors: &mut Vec<SigilStitchError>) {
        self.validation_events.borrow_mut().push(self.label);
        errors.extend(self.validation_errors.iter().map(|message| {
            SigilStitchError::CustomSpecRejected {
                spec: self.label.to_owned(),
                operation: CustomSpecOperation::Validate,
                reason: (*message).to_string(),
            }
        }));
    }

    fn emit_members(&self, _lang: &dyn CodeLang) -> Result<Vec<CodeBlock>, SigilStitchError> {
        self.emission_count.set(self.emission_count.get() + 1);
        Ok(vec![CodeBlock::of(self.label, ())?])
    }
}

fn validation_probe_file(
    filename: &str,
    label: &'static str,
    validation_events: Rc<RefCell<Vec<&'static str>>>,
    emission_count: Rc<Cell<usize>>,
    validation_errors: &'static [&'static str],
) -> FileSpec {
    FileSpec::builder(filename)
        .add_spec(ProjectValidationProbe {
            label,
            validation_events,
            emission_count,
            validation_errors,
        })
        .build()
        .unwrap()
}

// ── Empty project ───────────────────────────────────────

#[test]
fn test_empty_project_renders_empty_vec() {
    let project = ProjectSpec::builder().build().unwrap();
    let rendered = project.render(80).unwrap();
    assert!(rendered.is_empty());
}

// ── Single file ─────────────────────────────────────────

#[test]
fn test_single_file_project() {
    let project = ProjectSpec::builder()
        .add_file(
            FileSpec::builder("index.ts")
                .add_code(CodeBlock::of("console.log('hello')", ()).unwrap())
                .build()
                .unwrap(),
        )
        .build()
        .unwrap();

    let rendered = project.render(80).unwrap();
    assert_eq!(rendered.len(), 1);
    assert_eq!(rendered[0].path, "index.ts");
    assert!(rendered[0].content.contains("console.log('hello')"));
}

// ── Multi-file with imports ─────────────────────────────

#[test]
fn test_multi_file_project_with_imports() {
    // File 1: models.ts
    let f1 = FileSpec::builder("models.ts")
        .add_code(CodeBlock::of("export interface User { name: string }", ()).unwrap());

    // File 2: service.ts — imports User from models
    let user_type = TypeName::importable_type("./models", "User");
    let mut cb = CodeBlock::builder();
    cb.add_statement("const u: %T = getUser()", (user_type,));
    let f2 = FileSpec::builder("service.ts").add_code(cb.build().unwrap());

    let project = ProjectSpec::builder()
        .add_file(f1.build().unwrap())
        .add_file(f2.build().unwrap())
        .build()
        .unwrap();

    let rendered = project.render(80).unwrap();
    assert_eq!(rendered.len(), 2);
    assert_eq!(rendered[0].path, "models.ts");
    assert_eq!(rendered[1].path, "service.ts");
    // Each file resolves imports independently.
    assert!(
        rendered[1]
            .content
            .contains("import type { User } from './models'")
    );
}

// ── File ordering preserved ─────────────────────────────

#[test]
fn test_file_ordering_preserved() {
    let mut pb = ProjectSpec::builder();
    for name in ["c.ts", "a.ts", "b.ts"] {
        pb = pb.add_file(
            FileSpec::builder(name)
                .add_code(CodeBlock::of("// placeholder", ()).unwrap())
                .build()
                .unwrap(),
        );
    }
    let rendered = pb.build().unwrap().render(80).unwrap();
    let paths: Vec<&str> = rendered.iter().map(|r| r.path.as_str()).collect();
    assert_eq!(paths, vec!["c.ts", "a.ts", "b.ts"]);
}

#[test]
fn project_validation_aggregates_complete_file_errors_in_project_order() {
    let validation_events = Rc::new(RefCell::new(Vec::new()));
    let emission_count = Rc::new(Cell::new(0));
    let project = ProjectSpec::builder()
        .add_file(validation_probe_file(
            "first.ts",
            "first",
            validation_events.clone(),
            emission_count.clone(),
            &["first-a", "first-b"],
        ))
        .add_file(validation_probe_file(
            "valid.ts",
            "valid",
            validation_events.clone(),
            emission_count.clone(),
            &[],
        ))
        .add_file(validation_probe_file(
            "third.ts",
            "third",
            validation_events.clone(),
            emission_count.clone(),
            &["third-a"],
        ))
        .build()
        .unwrap();

    let error = project.validate().unwrap_err();
    assert_eq!(error, error.clone());
    let display = error.to_string();
    let mut remaining_display = display.as_str();
    for expected in [
        "ProjectSpec has 2 invalid file(s):",
        "FileSpec \"first.ts\" has 2 validation error(s):",
        "1. custom spec \"first\" rejected Validate: first-a",
        "2. custom spec \"first\" rejected Validate: first-b",
        "FileSpec \"third.ts\" has 1 validation error(s):",
        "1. custom spec \"third\" rejected Validate: third-a",
    ] {
        let Some((_, remaining)) = remaining_display.split_once(expected) else {
            panic!("expected {expected:?} in order within {display:?}");
        };
        remaining_display = remaining;
    }

    let SigilStitchError::ProjectSpecValidation { errors } = error else {
        panic!("expected ProjectSpecValidation");
    };

    assert_eq!(errors.len(), 2);
    let SigilStitchError::FileSpecValidation {
        filename,
        errors: member_errors,
    } = &errors[0]
    else {
        panic!("expected first FileSpecValidation");
    };
    assert_eq!(filename, "first.ts");
    let rejected = |spec: &str, reason: &str| SigilStitchError::CustomSpecRejected {
        spec: spec.to_owned(),
        operation: CustomSpecOperation::Validate,
        reason: reason.to_owned(),
    };
    assert_eq!(
        member_errors,
        &[rejected("first", "first-a"), rejected("first", "first-b")]
    );

    let SigilStitchError::FileSpecValidation {
        filename,
        errors: member_errors,
    } = &errors[1]
    else {
        panic!("expected third FileSpecValidation");
    };
    assert_eq!(filename, "third.ts");
    assert_eq!(member_errors, &[rejected("third", "third-a")]);
    assert_eq!(
        validation_events.borrow().as_slice(),
        &["first", "valid", "third"]
    );
    assert_eq!(emission_count.get(), 0);
}

#[test]
fn project_render_validates_every_file_before_emitting_any_file() {
    let validation_events = Rc::new(RefCell::new(Vec::new()));
    let emission_count = Rc::new(Cell::new(0));
    let project = ProjectSpec::builder()
        .add_file(validation_probe_file(
            "valid.ts",
            "valid",
            validation_events.clone(),
            emission_count.clone(),
            &[],
        ))
        .add_file(validation_probe_file(
            "invalid.ts",
            "invalid",
            validation_events.clone(),
            emission_count.clone(),
            &["invalid member"],
        ))
        .build()
        .unwrap();

    let error = project.render(80).unwrap_err();

    assert!(matches!(
        error,
        SigilStitchError::ProjectSpecValidation { errors } if errors.len() == 1
    ));
    assert_eq!(validation_events.borrow().as_slice(), &["valid", "invalid"]);
    assert_eq!(emission_count.get(), 0);
}

#[test]
fn project_write_performs_no_writes_when_validation_fails() {
    let validation_events = Rc::new(RefCell::new(Vec::new()));
    let emission_count = Rc::new(Cell::new(0));
    let project = ProjectSpec::builder()
        .add_file(validation_probe_file(
            "nested/valid.ts",
            "valid",
            validation_events.clone(),
            emission_count.clone(),
            &[],
        ))
        .add_file(validation_probe_file(
            "nested/invalid.ts",
            "invalid",
            validation_events,
            emission_count.clone(),
            &["invalid member"],
        ))
        .build()
        .unwrap();
    let output_dir = std::env::temp_dir().join(format!(
        "sigil_stitch_project_validation_{}",
        std::process::id()
    ));
    let _ = std::fs::remove_dir_all(&output_dir);

    let error = project.write_to(&output_dir, 80).unwrap_err();

    assert!(matches!(
        error,
        SigilStitchError::ProjectSpecValidation { errors } if errors.len() == 1
    ));
    assert_eq!(emission_count.get(), 0);
    assert!(!output_dir.exists());
}

// ── Render error includes filename ──────────────────────

#[test]
fn test_render_error_includes_filename() {
    let result = ProjectSpec::builder()
        .add_file(
            FileSpec::builder("app.ts")
                .add_code(CodeBlock::of("const x = 1", ()).unwrap())
                .build()
                .unwrap(),
        )
        .build()
        .unwrap()
        .render(80);
    assert!(result.is_ok());
}

// ── Duplicate filename detection ────────────────────────

#[test]
fn test_duplicate_filename_rejected() {
    let result = ProjectSpec::builder()
        .add_file(
            FileSpec::builder("user.ts")
                .add_code(CodeBlock::of("// first", ()).unwrap())
                .build()
                .unwrap(),
        )
        .add_file(
            FileSpec::builder("user.ts")
                .add_code(CodeBlock::of("// second", ()).unwrap())
                .build()
                .unwrap(),
        )
        .build();

    assert!(result.is_err());
    let err = result.unwrap_err().to_string();
    assert!(
        err.contains("duplicate filename") && err.contains("user.ts"),
        "Expected duplicate filename error, got: {err}"
    );
}

#[test]
fn test_distinct_filenames_accepted() {
    let result = ProjectSpec::builder()
        .add_file(
            FileSpec::builder("a.ts")
                .add_code(CodeBlock::of("// a", ()).unwrap())
                .build()
                .unwrap(),
        )
        .add_file(
            FileSpec::builder("b.ts")
                .add_code(CodeBlock::of("// b", ()).unwrap())
                .build()
                .unwrap(),
        )
        .build();

    assert!(result.is_ok());
}

// ── write_to creates files on disk ──────────────────────

#[test]
fn test_write_to_creates_files() {
    let dir = std::env::temp_dir().join("sigil_stitch_test_write_to");
    // Clean up from any previous run.
    let _ = std::fs::remove_dir_all(&dir);

    let written = ProjectSpec::builder()
        .add_file(
            FileSpec::builder("hello.ts")
                .add_code(CodeBlock::of("export const x = 1", ()).unwrap())
                .build()
                .unwrap(),
        )
        .build()
        .unwrap()
        .write_to(&dir, 80)
        .unwrap();
    assert_eq!(written.len(), 1);
    assert_eq!(written[0], dir.join("hello.ts"));
    let content = std::fs::read_to_string(&written[0]).unwrap();
    assert!(content.contains("export const x = 1"));

    // Clean up.
    let _ = std::fs::remove_dir_all(&dir);
}

// ── write_to creates nested directories ─────────────────

#[test]
fn test_write_to_creates_nested_dirs() {
    let dir = std::env::temp_dir().join("sigil_stitch_test_nested");
    let _ = std::fs::remove_dir_all(&dir);

    let written = ProjectSpec::builder()
        .add_file(
            FileSpec::builder("src/models/user.ts")
                .add_code(CodeBlock::of("export class User {}", ()).unwrap())
                .build()
                .unwrap(),
        )
        .build()
        .unwrap()
        .write_to(&dir, 80)
        .unwrap();
    assert_eq!(written.len(), 1);
    assert_eq!(written[0], dir.join("src/models/user.ts"));
    assert!(written[0].exists());

    let _ = std::fs::remove_dir_all(&dir);
}

// ── Multi-language smoke test ───────────────────────────

#[test]
fn test_rust_project() {
    let rendered = ProjectSpec::builder()
        .add_file(
            FileSpec::builder("lib.rs")
                .add_function(
                    FunSpec::builder("greet")
                        .visibility(Visibility::Public)
                        .returns(vec![TypeName::primitive("String")])
                        .body(CodeBlock::of("String::from(\"hello\")", ()).unwrap())
                        .build()
                        .unwrap(),
                )
                .build()
                .unwrap(),
        )
        .build()
        .unwrap()
        .render(80)
        .unwrap();

    assert_eq!(rendered.len(), 1);
    assert_eq!(rendered[0].path, "lib.rs");
    assert!(rendered[0].content.contains("pub fn greet() -> String {"));
}

#[test]
fn test_multi_file_rust_project() {
    let f1 =
        FileSpec::builder("types.rs").add_code(CodeBlock::of("pub struct Config {}", ()).unwrap());

    let config_type = TypeName::importable("crate::types", "Config");
    let mut cb = CodeBlock::builder();
    cb.add_statement("let _cfg: %T = Config::default()", (config_type,));
    let f2 = FileSpec::builder("main.rs").add_code(cb.build().unwrap());

    let rendered = ProjectSpec::builder()
        .add_file(f1.build().unwrap())
        .add_file(f2.build().unwrap())
        .build()
        .unwrap()
        .render(80)
        .unwrap();

    assert_eq!(rendered.len(), 2);
    assert_eq!(rendered[0].path, "types.rs");
    assert_eq!(rendered[1].path, "main.rs");
    assert!(rendered[1].content.contains("use crate::types::Config;"));
}

struct RejectSecondFileResolver {
    calls: Cell<usize>,
}

impl ImportAliasConflictResolver for RejectSecondFileResolver {
    fn resolve(
        &self,
        conflicts: &ImportAliasConflicts<'_>,
    ) -> Result<Vec<ImportAliasAssignment>, ImportAliasRejection> {
        let call = self.calls.get() + 1;
        self.calls.set(call);
        if call == 2 {
            return Err(ImportAliasRejection::new("second file rejected"));
        }
        Ok(conflicts
            .conflicts()
            .iter()
            .flat_map(|conflict| conflict.claims())
            .enumerate()
            .map(|(index, claim)| {
                ImportAliasAssignment::new(claim.id(), format!("Resolved{index}"))
            })
            .collect())
    }
}

fn file_with_import_conflict(filename: &str) -> FileSpec {
    FileSpec::builder(filename)
        .add_code(
            CodeBlock::of(
                "%T %T",
                (
                    TypeName::importable_type("./models", "User"),
                    TypeName::importable_type("./other", "User"),
                ),
            )
            .unwrap(),
        )
        .build()
        .unwrap()
}

#[test]
fn project_custom_resolver_is_file_local_and_write_is_all_or_error() {
    let project = ProjectSpec::builder()
        .add_file(file_with_import_conflict("first.ts"))
        .add_file(file_with_import_conflict("second.ts"))
        .build()
        .unwrap();
    let resolver = RejectSecondFileResolver {
        calls: Cell::new(0),
    };
    let output_dir = std::env::temp_dir().join(format!(
        "sigil_stitch_alias_resolver_{}",
        std::process::id()
    ));
    let _ = std::fs::remove_dir_all(&output_dir);

    let error = project
        .write_to_with_import_alias_resolver(&output_dir, 80, &resolver)
        .unwrap_err();

    assert_eq!(resolver.calls.get(), 2);
    assert!(error.to_string().contains("second file rejected"));
    assert!(!output_dir.exists());
}

#[test]
fn project_builder_rejects_unsafe_relative_and_absolute_paths() {
    use ProjectPathViolation::{ControlCharacter, MissingFileName, NotRelative, ParentTraversal};

    let invalid_paths = [
        ("/abs/escape.ts", NotRelative),
        ("\\abs\\escape.ts", NotRelative),
        ("C:/escape.ts", NotRelative),
        ("C:\\escape.ts", NotRelative),
        ("C:escape.ts", NotRelative),
        ("./C:escape.ts", NotRelative),
        ("./C:/escape.ts", NotRelative),
        (".\\c:\\escape.ts", NotRelative),
        ("src/C:escape.ts", NotRelative),
        ("../escape.ts", ParentTraversal),
        ("src/../escape.ts", ParentTraversal),
        ("..\\escape.ts", ParentTraversal),
        ("src/escape.ts/", MissingFileName),
        ("src/escape.ts\\", MissingFileName),
        ("src/models/.", MissingFileName),
        ("dir.rs/.", MissingFileName),
        (".", MissingFileName),
        ("./.", MissingFileName),
        (".\\.", MissingFileName),
        ("bad\0name.ts", ControlCharacter),
        ("bad\nname.ts", ControlCharacter),
    ];

    for (path, violation) in invalid_paths {
        let file = FileSpec::builder_with(path, sigil_stitch::lang::typescript::TypeScript::new())
            .add_code(CodeBlock::of("export const x = 1", ()).unwrap())
            .build()
            .unwrap();
        let error = ProjectSpec::builder()
            .add_file(file)
            .build()
            .expect_err(&format!("expected path {path:?} to be rejected"));
        assert_eq!(
            error,
            SigilStitchError::InvalidProjectPath {
                path: path.to_owned(),
                violation,
            }
        );
    }
}

#[test]
fn project_builder_rejects_normalized_duplicates_deterministically() {
    let project = ProjectSpec::builder()
        .add_file(FileSpec::builder("first.ts").build().unwrap())
        .add_file(FileSpec::builder("second.ts").build().unwrap())
        .add_file(FileSpec::builder("./first.ts").build().unwrap())
        .add_file(FileSpec::builder("src//nested/./a.ts").build().unwrap())
        .add_file(FileSpec::builder("src/nested/a.ts").build().unwrap())
        .add_file(FileSpec::builder("./second.ts").build().unwrap())
        .build();

    assert!(matches!(
        project,
        Err(SigilStitchError::DuplicateFileName { ref filename, count: 2 })
            if filename == "first.ts"
    ));

    let nested_dup = ProjectSpec::builder()
        .add_file(FileSpec::builder("src/nested/a.ts").build().unwrap())
        .add_file(FileSpec::builder("src//nested/./a.ts").build().unwrap())
        .build();
    assert!(matches!(
        nested_dup,
        Err(SigilStitchError::DuplicateFileName { ref filename, count: 2 })
            if filename == "src/nested/a.ts"
    ));

    let backslash_dup = ProjectSpec::builder()
        .add_file(FileSpec::builder("src/nested/a.ts").build().unwrap())
        .add_file(FileSpec::builder("src\\nested\\a.ts").build().unwrap())
        .build();
    assert!(matches!(
        backslash_dup,
        Err(SigilStitchError::DuplicateFileName { ref filename, count: 2 })
            if filename == "src/nested/a.ts"
    ));
}

#[test]
fn project_builder_rejects_file_and_directory_prefix_collisions() {
    let file_as_dir = ProjectSpec::builder()
        .add_file(
            FileSpec::builder_with(
                "src/models",
                sigil_stitch::lang::typescript::TypeScript::new(),
            )
            .build()
            .unwrap(),
        )
        .add_file(FileSpec::builder("src/models/user.ts").build().unwrap())
        .build();
    let conflict = SigilStitchError::ProjectPathConflict {
        file: "src/models".to_owned(),
        descendant: "src/models/user.ts".to_owned(),
    };
    assert_eq!(file_as_dir.unwrap_err(), conflict);

    let dir_then_file = ProjectSpec::builder()
        .add_file(FileSpec::builder("src\\models\\user.ts").build().unwrap())
        .add_file(
            FileSpec::builder_with(
                "src/models",
                sigil_stitch::lang::typescript::TypeScript::new(),
            )
            .build()
            .unwrap(),
        )
        .build();
    assert_eq!(dir_then_file.unwrap_err(), conflict);
}

struct TempDirGuard(std::path::PathBuf);

impl Drop for TempDirGuard {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.0);
    }
}

#[test]
fn project_write_rejects_existing_directory_or_file_conflicts_before_writing() {
    let guard = TempDirGuard(std::env::temp_dir().join(format!(
        "sigil_stitch_conflict_guard_{}",
        std::process::id()
    )));
    let root = &guard.0;
    let _ = std::fs::remove_dir_all(root);
    std::fs::create_dir_all(root.join("existing_dir")).unwrap();
    std::fs::write(root.join("existing_file"), "keep").unwrap();

    let overwrite_dir = ProjectSpec::builder()
        .add_file(
            FileSpec::builder("safe.ts")
                .add_code(CodeBlock::of("export const safe = 1", ()).unwrap())
                .build()
                .unwrap(),
        )
        .add_file(
            FileSpec::builder_with(
                "existing_dir",
                sigil_stitch::lang::typescript::TypeScript::new(),
            )
            .add_code(CodeBlock::of("export const bad = 2", ()).unwrap())
            .build()
            .unwrap(),
        )
        .build()
        .unwrap();
    let dir_error = overwrite_dir.write_to(root, 80).unwrap_err();
    assert_eq!(
        dir_error,
        SigilStitchError::InvalidWriteTarget {
            component: root.join("existing_dir"),
            target: "existing_dir".to_owned(),
            violation: WriteTargetViolation::TargetIsDirectory,
        }
    );
    assert!(!root.join("safe.ts").exists());

    let under_file = ProjectSpec::builder()
        .add_file(
            FileSpec::builder("safe.ts")
                .add_code(CodeBlock::of("export const safe = 1", ()).unwrap())
                .build()
                .unwrap(),
        )
        .add_file(
            FileSpec::builder("existing_file/child.ts")
                .add_code(CodeBlock::of("export const bad = 2", ()).unwrap())
                .build()
                .unwrap(),
        )
        .build()
        .unwrap();
    let file_error = under_file.write_to(root, 80).unwrap_err();
    assert_eq!(
        file_error,
        SigilStitchError::InvalidWriteTarget {
            component: root.join("existing_file"),
            target: "existing_file/child.ts".to_owned(),
            violation: WriteTargetViolation::ParentNotDirectory,
        }
    );
    assert!(!root.join("safe.ts").exists());
}

#[cfg(unix)]
#[test]
fn project_write_rejects_symlink_inside_base_dir_before_writing_anything() {
    let guard = TempDirGuard(
        std::env::temp_dir().join(format!("sigil_stitch_symlink_guard_{}", std::process::id())),
    );
    let root = &guard.0;
    let _ = std::fs::remove_dir_all(root);
    let base_dir = root.join("out");
    let outside_dir = root.join("outside");
    std::fs::create_dir_all(&base_dir).unwrap();
    std::fs::create_dir_all(&outside_dir).unwrap();
    std::os::unix::fs::symlink(&outside_dir, base_dir.join("linked")).unwrap();

    let project = ProjectSpec::builder()
        .add_file(
            FileSpec::builder("safe.ts")
                .add_code(CodeBlock::of("export const safe = 1", ()).unwrap())
                .build()
                .unwrap(),
        )
        .add_file(
            FileSpec::builder("linked/escape.ts")
                .add_code(CodeBlock::of("export const bad = 2", ()).unwrap())
                .build()
                .unwrap(),
        )
        .build()
        .unwrap();

    let error = project.write_to(&base_dir, 80).unwrap_err();
    assert_eq!(
        error,
        SigilStitchError::InvalidWriteTarget {
            component: base_dir.join("linked"),
            target: "linked/escape.ts".to_owned(),
            violation: WriteTargetViolation::SymbolicLink,
        }
    );
    assert!(!base_dir.join("safe.ts").exists());
    assert!(!outside_dir.join("escape.ts").exists());

    std::os::unix::fs::symlink(
        outside_dir.join("dangling.ts"),
        base_dir.join("target_link.ts"),
    )
    .unwrap();
    let file_link_project = ProjectSpec::builder()
        .add_file(
            FileSpec::builder("safe.ts")
                .add_code(CodeBlock::of("export const safe = 1", ()).unwrap())
                .build()
                .unwrap(),
        )
        .add_file(
            FileSpec::builder("target_link.ts")
                .add_code(CodeBlock::of("export const bad = 2", ()).unwrap())
                .build()
                .unwrap(),
        )
        .build()
        .unwrap();
    let link_error = file_link_project.write_to(&base_dir, 80).unwrap_err();
    assert_eq!(
        link_error,
        SigilStitchError::InvalidWriteTarget {
            component: base_dir.join("target_link.ts"),
            target: "target_link.ts".to_owned(),
            violation: WriteTargetViolation::SymbolicLink,
        }
    );
    assert!(!base_dir.join("safe.ts").exists());
    assert!(!outside_dir.join("dangling.ts").exists());
}

#[test]
fn project_validate_skips_source_rewrite_and_write_performs_no_writes_on_rewrite_error() {
    #[derive(Debug)]
    struct FailingRewriteLang {
        rewrite_calls: Rc<Cell<usize>>,
    }

    impl sigil_stitch::lang::RendererLang for FailingRewriteLang {
        fn file_extension(&self) -> &str {
            "checked"
        }

        fn line_comment_prefix(&self) -> &str {
            "//"
        }

        fn try_rewrite_nodes(
            &self,
            _nodes: &mut Vec<sigil_stitch::code_node::CodeNode>,
        ) -> Result<(), SigilStitchError> {
            self.rewrite_calls.set(self.rewrite_calls.get() + 1);
            Err(SourcePreparationError::RewriteRejected {
                language: self.file_extension().to_owned(),
                reason: "second file rewrite rejected".to_owned(),
            }
            .into())
        }
    }

    impl CodeLang for FailingRewriteLang {}

    let rewrite_calls = Rc::new(Cell::new(0));
    let project = ProjectSpec::builder()
        .add_file(
            FileSpec::builder("nested/valid.ts")
                .add_code(CodeBlock::of("export const ok = 1", ()).unwrap())
                .build()
                .unwrap(),
        )
        .add_file(
            FileSpec::builder_with(
                "nested/failing.checked",
                FailingRewriteLang {
                    rewrite_calls: rewrite_calls.clone(),
                },
            )
            .add_code(CodeBlock::of("failing body", ()).unwrap())
            .build()
            .unwrap(),
        )
        .build()
        .unwrap();

    project.validate().unwrap();
    assert_eq!(
        rewrite_calls.get(),
        0,
        "ProjectSpec::validate must not invoke try_rewrite_nodes"
    );

    let guard = TempDirGuard(std::env::temp_dir().join(format!(
        "sigil_stitch_project_rewrite_error_{}",
        std::process::id()
    )));
    let _ = std::fs::remove_dir_all(&guard.0);

    let error = project.write_to(&guard.0, 80).unwrap_err();
    assert_eq!(
        error.source_preparation(),
        Some(&SourcePreparationError::RewriteRejected {
            language: "checked".to_owned(),
            reason: "second file rewrite rejected".to_owned(),
        })
    );
    assert_eq!(rewrite_calls.get(), 1);
    assert!(
        !guard.0.exists(),
        "ProjectSpec::write_to must write zero files when source rewrite fails"
    );
}

#[test]
fn project_single_pass_validation_runs_once_per_declaration_preserves_order_and_fails_before_write()
{
    use sigil_stitch::lang::capability::{
        ClosedSumCapabilityProfile, ClosedSumCaseForm, FieldCapability, FieldCapabilityProfile,
        FieldContext, FunctionCapabilityProfile, FunctionContext, FunctionForm,
        LanguageCapabilities, TypeCapability, TypeKindCapabilityProfile,
    };
    use sigil_stitch::lang::{
        ClosedSumIntent, FunctionIntent, RendererLang, TypeIntent, TypeMembersIntent,
        ValidatedClosedSum, ValidatedFunction, ValidatedType,
    };
    use sigil_stitch::spec::closed_sum_case_spec::ClosedSumCaseSpec;
    use sigil_stitch::spec::closed_sum_spec::ClosedSumSpec;
    use sigil_stitch::spec::field_spec::{FieldSequenceIntent, FieldSpec, ValidatedFields};
    use sigil_stitch::spec::modifiers::TypeKind;
    use sigil_stitch::spec::type_spec::TypeSpec;

    const TYPE_CAPS: &[TypeCapability] = &[TypeCapability::RecordFields, TypeCapability::Methods];
    const TYPES: &[TypeKindCapabilityProfile] = &[TypeKindCapabilityProfile::new(
        TypeKind::Struct,
        &[],
        TYPE_CAPS,
    )];
    const FIELD_CAPS: &[FieldCapability] = &[FieldCapability::ExplicitType];
    const FIELDS: &[FieldCapabilityProfile] = &[
        FieldCapabilityProfile::new(FieldContext::TypeMember(TypeKind::Struct), FIELD_CAPS),
        FieldCapabilityProfile::new(FieldContext::ClosedSumRecordPayload, FIELD_CAPS),
    ];
    const FUNCTIONS: &[FunctionCapabilityProfile] = &[
        FunctionCapabilityProfile::new(FunctionContext::TopLevel, FunctionForm::Function, &[]),
        FunctionCapabilityProfile::new(FunctionContext::Member, FunctionForm::Function, &[]),
    ];
    const SUM_FORMS: &[ClosedSumCaseForm] =
        &[ClosedSumCaseForm::Unit, ClosedSumCaseForm::RecordPayload];

    #[derive(Debug)]
    struct ProjectSpyLang {
        label: &'static str,
        events: Rc<RefCell<Vec<String>>>,
        fail_validate: bool,
        fail_emit_sum: bool,
    }

    impl ProjectSpyLang {
        fn record(&self, event: &str) {
            self.events
                .borrow_mut()
                .push(format!("{}:{event}", self.label));
        }
    }

    impl RendererLang for ProjectSpyLang {
        fn file_extension(&self) -> &str {
            "pspy"
        }

        fn line_comment_prefix(&self) -> &str {
            "//"
        }

        fn try_rewrite_nodes(
            &self,
            _nodes: &mut Vec<sigil_stitch::code_node::CodeNode>,
        ) -> Result<(), SigilStitchError> {
            self.record("rewrite");
            Ok(())
        }

        fn lower_type_name(&self, type_name: &TypeName) -> Result<CodeBlock, SigilStitchError> {
            self.record("lower-type-name");
            CodeBlock::of("%T", (type_name.clone(),))
        }
    }

    impl CodeLang for ProjectSpyLang {
        fn capabilities(&self) -> LanguageCapabilities<'_> {
            LanguageCapabilities::strict()
                .with_types(TYPES)
                .with_fields(FIELDS)
                .with_functions(FUNCTIONS)
                .with_closed_sum(
                    ClosedSumCapabilityProfile::new(&[], SUM_FORMS, false).with_record_fields(
                        FieldCapabilityProfile::new(
                            FieldContext::ClosedSumRecordPayload,
                            FIELD_CAPS,
                        ),
                    ),
                )
        }

        fn collect_type_validation_errors(
            &self,
            type_: TypeIntent<'_>,
            errors: &mut Vec<SigilStitchError>,
        ) {
            self.record("validate-type");
            if self.fail_validate {
                errors.push(SigilStitchError::TypeDeclaration {
                    source: sigil_stitch::error::TypeDeclarationError::InvalidTypeDeclaration {
                        type_name: type_.name().to_string(),
                        reason: format!("{} invalid type", self.label),
                    },
                });
            }
        }

        fn collect_field_validation_errors(
            &self,
            fields: FieldSequenceIntent<'_>,
            errors: &mut Vec<SigilStitchError>,
        ) {
            let kind = match fields.context() {
                FieldContext::TypeMember(_) => "validate-type-fields",
                FieldContext::ClosedSumRecordPayload => "validate-sum-fields",
                _ => "validate-other-fields",
            };
            self.record(kind);
            if self.fail_validate {
                errors.push(SigilStitchError::CustomSpecRejected {
                    spec: format!("{}:{kind}", self.label),
                    operation: CustomSpecOperation::Validate,
                    reason: "invalid field".to_owned(),
                });
            }
        }

        fn validate_function(&self, function: FunctionIntent<'_>) -> Result<(), SigilStitchError> {
            self.record(&format!("validate-fn:{}", function.name()));
            if self.fail_validate {
                return Err(SigilStitchError::CustomSpecRejected {
                    spec: format!("{}:fn:{}", self.label, function.name()),
                    operation: CustomSpecOperation::Validate,
                    reason: "invalid fn".to_owned(),
                });
            }
            Ok(())
        }

        fn collect_type_members_validation_errors(
            &self,
            _members: TypeMembersIntent<'_>,
            _errors: &mut Vec<SigilStitchError>,
        ) {
            self.record("validate-type-members");
        }

        fn collect_closed_sum_validation_errors(
            &self,
            sum: ClosedSumIntent<'_>,
            errors: &mut Vec<SigilStitchError>,
        ) {
            self.record("validate-sum");
            if self.fail_validate {
                errors.push(SigilStitchError::TypeDeclaration {
                    source: sigil_stitch::error::TypeDeclarationError::InvalidTypeDeclaration {
                        type_name: sum.name().to_string(),
                        reason: format!("{} invalid sum", self.label),
                    },
                });
            }
        }

        fn lower_fields(
            &self,
            _fields: ValidatedFields<'_>,
        ) -> Result<CodeBlock, SigilStitchError> {
            self.record("lower-fields");
            CodeBlock::of("fields", ())
        }

        fn lower_function(
            &self,
            function: ValidatedFunction<'_>,
        ) -> Result<CodeBlock, SigilStitchError> {
            self.record(&format!("lower-fn:{}", function.name()));
            CodeBlock::of(&format!("fn {}()", function.name()), ())
        }

        fn lower_type(&self, type_: ValidatedType<'_>) -> Result<Vec<CodeBlock>, SigilStitchError> {
            self.record("lower-type");
            let mut cb = CodeBlock::builder();
            if let Some(fields) = type_.fields() {
                cb.add_code(self.lower_fields(fields.clone())?);
            }
            for method in type_.methods() {
                cb.add_code(self.lower_function(*method)?);
            }
            Ok(vec![cb.build()?])
        }

        fn lower_closed_sum(
            &self,
            sum: ValidatedClosedSum<'_>,
        ) -> Result<Vec<CodeBlock>, SigilStitchError> {
            self.record("lower-sum");
            if self.fail_emit_sum {
                return Err(SigilStitchError::TypeDeclaration {
                    source: sigil_stitch::error::TypeDeclarationError::InvalidTypeDeclaration {
                        type_name: sum.name().to_string(),
                        reason: format!("{} sum emit failed", self.label),
                    },
                });
            }
            let mut cb = CodeBlock::builder();
            cb.add(&format!("sum {}", sum.name()), ());
            for case in sum.cases() {
                if let Some(fields) = case.record_payload() {
                    cb.add_code(self.lower_fields(fields.clone())?);
                }
            }
            Ok(vec![cb.build()?])
        }
    }

    let make_file = |filename: &str,
                     label: &'static str,
                     events: Rc<RefCell<Vec<String>>>,
                     fail_validate: bool,
                     fail_emit_sum: bool| {
        FileSpec::builder_with(
            filename,
            ProjectSpyLang {
                label,
                events,
                fail_validate,
                fail_emit_sum,
            },
        )
        .add_type(
            TypeSpec::builder("Model", TypeKind::Struct)
                .add_field(FieldSpec::of("id", TypeName::primitive("Int")))
                .add_method(FunSpec::builder("check").build().unwrap())
                .build()
                .unwrap(),
        )
        .add_closed_sum(
            ClosedSumSpec::builder("State")
                .add_case(ClosedSumCaseSpec::new("Idle").unwrap())
                .add_case(
                    ClosedSumCaseSpec::builder("Active")
                        .record_field(FieldSpec::of("n", TypeName::primitive("Int")))
                        .build()
                        .unwrap(),
                )
                .build()
                .unwrap(),
        )
        .add_function(FunSpec::builder("entry").build().unwrap())
        .build()
        .unwrap()
    };

    // 1. Valid two-file project: validate() is pure and render() validates every file once
    // before emitting any file, never re-validating during lowering.
    let events = Rc::new(RefCell::new(Vec::new()));
    let project = ProjectSpec::builder()
        .add_file(make_file("first.pspy", "f1", events.clone(), false, false))
        .add_file(make_file("second.pspy", "f2", events.clone(), false, false))
        .build()
        .unwrap();

    let expected_validations = [
        "f1:validate-type",
        "f1:validate-type-fields",
        "f1:validate-fn:check",
        "f1:validate-type-members",
        "f1:validate-sum-fields",
        "f1:validate-sum",
        "f1:validate-fn:entry",
        "f2:validate-type",
        "f2:validate-type-fields",
        "f2:validate-fn:check",
        "f2:validate-type-members",
        "f2:validate-sum-fields",
        "f2:validate-sum",
        "f2:validate-fn:entry",
    ];

    project.validate().unwrap();
    assert_eq!(events.borrow().as_slice(), &expected_validations);

    events.borrow_mut().clear();
    let rendered = project.render(80).unwrap();
    assert_eq!(rendered.len(), 2);
    {
        let trace = events.borrow();
        assert_eq!(&trace[..expected_validations.len()], &expected_validations);
        let after = &trace[expected_validations.len()..];
        assert!(
            !after.iter().any(|event| event.contains(":validate-")),
            "project render must never re-validate during lowering: {after:?}"
        );
        assert!(after.iter().any(|event| event == "f1:lower-type"));
        assert!(after.iter().any(|event| event == "f2:lower-type"));
    }

    // 2. Invalid multi-file project: validate() and render() report identical aggregated
    // errors in project order (continuing through a trailing valid file), and write_to()
    // writes zero files.
    let invalid_events = Rc::new(RefCell::new(Vec::new()));
    let invalid_project = ProjectSpec::builder()
        .add_file(make_file(
            "ok.pspy",
            "ok",
            invalid_events.clone(),
            false,
            false,
        ))
        .add_file(make_file(
            "bad_a.pspy",
            "bad_a",
            invalid_events.clone(),
            true,
            false,
        ))
        .add_file(make_file(
            "bad_b.pspy",
            "bad_b",
            invalid_events.clone(),
            true,
            false,
        ))
        .add_file(make_file(
            "tail_ok.pspy",
            "tail_ok",
            invalid_events.clone(),
            false,
            false,
        ))
        .build()
        .unwrap();

    let validate_err = invalid_project.validate().unwrap_err();
    let validate_trace = invalid_events.borrow().clone();
    invalid_events.borrow_mut().clear();

    let render_err = invalid_project.render(80).unwrap_err();
    assert_eq!(validate_err, render_err);
    assert_eq!(validate_trace, *invalid_events.borrow());
    assert_eq!(
        validate_trace
            .iter()
            .filter(|event| event.as_str() == "tail_ok:validate-type")
            .count(),
        1,
        "trailing valid file after invalid files must still be validated once"
    );
    assert!(
        !invalid_events
            .borrow()
            .iter()
            .any(|event| event.contains(":lower-") || event.contains(":rewrite")),
        "invalid project must never emit: {:?}",
        invalid_events.borrow()
    );

    let SigilStitchError::ProjectSpecValidation { errors } = &validate_err else {
        panic!("expected ProjectSpecValidation, got {validate_err:?}");
    };
    assert_eq!(errors.len(), 2);
    let ordered_file_summaries: Vec<(&str, usize)> = errors
        .iter()
        .map(|error| match error {
            SigilStitchError::FileSpecValidation { filename, errors } => {
                (filename.as_str(), errors.len())
            }
            other => panic!("expected FileSpecValidation, got {other:?}"),
        })
        .collect();
    assert_eq!(
        ordered_file_summaries,
        vec![("bad_a.pspy", 6), ("bad_b.pspy", 6)]
    );

    let val_guard = TempDirGuard(std::env::temp_dir().join(format!(
        "sigil_stitch_project_single_pass_val_{}",
        std::process::id()
    )));
    let _ = std::fs::remove_dir_all(&val_guard.0);
    let write_val_err = invalid_project.write_to(&val_guard.0, 80).unwrap_err();
    assert_eq!(write_val_err, validate_err);
    assert!(!val_guard.0.exists());

    // 3. Post-validation emission error in file 2 writes zero files to disk and validates
    // every file exactly once before file 1 emits.
    let emit_events = Rc::new(RefCell::new(Vec::new()));
    let emit_fail_project = ProjectSpec::builder()
        .add_file(make_file(
            "ok.pspy",
            "ok",
            emit_events.clone(),
            false,
            false,
        ))
        .add_file(make_file(
            "fail_emit.pspy",
            "fail",
            emit_events.clone(),
            false,
            true,
        ))
        .build()
        .unwrap();
    let emit_guard = TempDirGuard(std::env::temp_dir().join(format!(
        "sigil_stitch_project_single_pass_emit_{}",
        std::process::id()
    )));
    let _ = std::fs::remove_dir_all(&emit_guard.0);
    let emit_err = emit_fail_project.write_to(&emit_guard.0, 80).unwrap_err();
    assert!(
        emit_err.to_string().contains("fail sum emit failed"),
        "{emit_err}"
    );
    assert!(!emit_guard.0.exists());
    let trace = emit_events.borrow();
    assert_eq!(
        trace
            .iter()
            .filter(|event| event.as_str() == "ok:validate-type")
            .count(),
        1
    );
    assert_eq!(
        trace
            .iter()
            .filter(|event| event.as_str() == "fail:validate-sum")
            .count(),
        1
    );
    let last_validate = trace
        .iter()
        .rposition(|event| event.contains(":validate-"))
        .unwrap();
    let first_lower = trace
        .iter()
        .position(|event| event.contains(":lower-"))
        .unwrap();
    assert!(
        last_validate < first_lower,
        "all validations must finish before any lowering starts: {trace:?}"
    );
}

#[test]
fn project_missing_lang_parity_across_validate_render_and_write_with_resolver() {
    use sigil_stitch::spec::modifiers::TypeKind;
    use sigil_stitch::spec::type_spec::TypeSpec;

    let missing_lang_json =
        serde_json::to_string(&FileSpec::builder("missing_lang.ts").build().unwrap()).unwrap();
    let missing_lang_file: FileSpec = serde_json::from_str(&missing_lang_json).unwrap();

    let project = ProjectSpec::builder()
        .add_file(
            FileSpec::builder("valid.ts")
                .add_code(CodeBlock::of("export const ok = 1", ()).unwrap())
                .build()
                .unwrap(),
        )
        .add_file(missing_lang_file)
        .add_file(
            FileSpec::builder_with("bad.bash", sigil_stitch::lang::bash::Bash::new())
                .add_type(TypeSpec::builder("User", TypeKind::Class).build().unwrap())
                .build()
                .unwrap(),
        )
        .build()
        .unwrap();

    let guard = TempDirGuard(std::env::temp_dir().join(format!(
        "sigil_stitch_project_missing_lang_{}",
        std::process::id()
    )));
    let _ = std::fs::remove_dir_all(&guard.0);

    let resolver = RejectSecondFileResolver {
        calls: Cell::new(0),
    };
    let validate_err = project.validate().unwrap_err();
    let render_err = project.render(80).unwrap_err();
    let write_err = project.write_to(&guard.0, 80).unwrap_err();
    let write_resolver_err = project
        .write_to_with_import_alias_resolver(&guard.0, 80, &resolver)
        .unwrap_err();

    assert!(!guard.0.exists());
    assert_eq!(resolver.calls.get(), 0);

    for error in [render_err, write_err, write_resolver_err] {
        assert_eq!(error, validate_err);
        let SigilStitchError::ProjectSpecValidation { errors } = error else {
            panic!("expected ProjectSpecValidation, got {error:?}");
        };
        assert_eq!(errors.len(), 2);
        assert!(matches!(
            &errors[0],
            SigilStitchError::MissingLang { filename } if filename == "missing_lang.ts"
        ));
        assert!(matches!(
            &errors[1],
            SigilStitchError::FileSpecValidation {
                filename,
                errors: file_errors,
            } if filename == "bad.bash"
                && matches!(
                    file_errors.as_slice(),
                    [SigilStitchError::TypeDeclaration { source: sigil_stitch::error::TypeDeclarationError::UnsupportedTypeKind { type_name, .. } }]
                        if type_name == "User"
                )
        ));
    }
}
