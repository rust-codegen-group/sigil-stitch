use std::cell::RefCell;
use std::rc::Rc;

use sigil_stitch::code_block::{CodeBlock, CommentArg};
use sigil_stitch::code_node::{BlockIntent, CodeNode, TrailingCommaPolicy};
use sigil_stitch::error::{RenderError, RenderEvent, SigilStitchError, SourcePreparationError};
use sigil_stitch::import::{ImportEntry, ImportGroup};
use sigil_stitch::lang::{CodeLang, RendererLang};
use sigil_stitch::spec::file_spec::FileSpec;
use sigil_stitch::spec::fun_spec::FunSpec;
use sigil_stitch::spec::modifiers::TypeKind;
use sigil_stitch::spec::parameter_spec::ParameterSpec;
use sigil_stitch::spec::type_spec::TypeSpec;
use sigil_stitch::type_name::TypeName;

use crate::shared::languages as languages_registry;

fn languages() -> impl Iterator<Item = Box<dyn CodeLang>> {
    languages_registry::BUILT_IN_LANGUAGES
        .into_iter()
        .map(|language| language.adapter())
}

#[derive(Clone, Copy)]
struct RendererIntentCase {
    intent: BlockIntent,
    condition: &'static str,
}

const RENDERER_INTENT_CASES: &[RendererIntentCase] = &[
    RendererIntentCase {
        intent: BlockIntent::Generic,
        condition: "custom block",
    },
    RendererIntentCase {
        intent: BlockIntent::If,
        condition: "if ready",
    },
    RendererIntentCase {
        intent: BlockIntent::ElseIf,
        condition: "elif ready",
    },
    RendererIntentCase {
        intent: BlockIntent::Else,
        condition: "else",
    },
    RendererIntentCase {
        intent: BlockIntent::For,
        condition: "for item",
    },
    RendererIntentCase {
        intent: BlockIntent::While,
        condition: "while ready",
    },
    RendererIntentCase {
        intent: BlockIntent::Until,
        condition: "until ready",
    },
    RendererIntentCase {
        intent: BlockIntent::Case,
        condition: "case value",
    },
    RendererIntentCase {
        intent: BlockIntent::Match,
        condition: "match value",
    },
    RendererIntentCase {
        intent: BlockIntent::Try,
        condition: "try value",
    },
    RendererIntentCase {
        intent: BlockIntent::Class,
        condition: "class Widget",
    },
    RendererIntentCase {
        intent: BlockIntent::Instance,
        condition: "instance Widget",
    },
    RendererIntentCase {
        intent: BlockIntent::Module,
        condition: "module Widget",
    },
    RendererIntentCase {
        intent: BlockIntent::ModuleType,
        condition: "module type Widget",
    },
    RendererIntentCase {
        intent: BlockIntent::Do,
        condition: "do",
    },
    RendererIntentCase {
        intent: BlockIntent::Function,
        condition: "function call",
    },
    RendererIntentCase {
        intent: BlockIntent::Lambda,
        condition: "lambda value",
    },
];

#[derive(Clone, Copy)]
struct ExpectedRendererEvents {
    indent: &'static str,
    statement_end: &'static str,
    block_open: &'static str,
    block_close: &'static str,
    branch_transition: &'static str,
}

fn expected_renderer_events(language: &str, intent: BlockIntent) -> ExpectedRendererEvents {
    let (indent, statement_end, default_open, default_close, default_transition) = match language {
        "bash" => ("    ", "", " {", "}", ""),
        "c" => ("    ", ";", " {", "}", "} "),
        "cpp" => ("    ", ";", " {", "}", "} "),
        "csharp" => ("    ", ";", "\n{", "}", "}\n"),
        "dart" => ("  ", ";", " {", "}", "} "),
        "go" => ("\t", "", " {", "}", "} "),
        "haskell" => ("  ", "", " =", "", ""),
        "java" => ("    ", ";", " {", "}", "} "),
        "javascript" => ("  ", ";", " {", "}", "} "),
        "kotlin" => ("    ", "", " {", "}", "} "),
        "lua" => ("  ", "", "", "end", ""),
        "ocaml" => ("  ", "", " =", "", ""),
        "php" => ("    ", ";", " {", "}", "} "),
        "python" => ("    ", "", ":", "", ""),
        "ruby" => ("  ", "", "", "end", ""),
        "rust" => ("    ", ";", " {", "}", "} "),
        "scala" => ("  ", "", " {", "}", "} "),
        "swift" => ("    ", "", " {", "}", "} "),
        "typescript" => ("  ", ";", " {", "}", "} "),
        "zsh" => ("    ", "", " {", "}", ""),
        _ => panic!("missing renderer-event expectations for {language}"),
    };

    let (block_open, block_close, branch_transition) = match (language, intent) {
        ("bash", BlockIntent::If | BlockIntent::ElseIf) => ("; then", "fi", ""),
        ("bash", BlockIntent::Else) => ("", "}", ""),
        ("bash", BlockIntent::For | BlockIntent::While | BlockIntent::Until) => {
            ("; do", "done", "")
        }
        ("bash", BlockIntent::Case) => (" in", "esac", ""),
        ("haskell", BlockIntent::Class | BlockIntent::Instance) => (" where", "", ""),
        ("haskell", BlockIntent::Do | BlockIntent::Else) => ("", "", ""),
        ("haskell", BlockIntent::If | BlockIntent::ElseIf) => (" then", "", ""),
        ("haskell", BlockIntent::Case) => (" of", "", ""),
        ("lua", BlockIntent::If | BlockIntent::ElseIf) => (" then", "end", ""),
        ("lua", BlockIntent::For | BlockIntent::While) => (" do", "end", ""),
        ("ocaml", BlockIntent::ModuleType) => (" = sig", "end", "end "),
        ("ocaml", BlockIntent::Module) => (" = struct", "end", "end "),
        ("ocaml", BlockIntent::Match | BlockIntent::Try | BlockIntent::Else) => ("", "", ""),
        ("ocaml", BlockIntent::If | BlockIntent::ElseIf) => (" then", "", ""),
        ("ocaml", BlockIntent::For | BlockIntent::While) => (" do", "done", "done "),
        ("zsh", BlockIntent::If | BlockIntent::ElseIf) => ("; then", "fi", ""),
        ("zsh", BlockIntent::Else) => ("", "}", ""),
        ("zsh", BlockIntent::For | BlockIntent::While | BlockIntent::Until) => ("; do", "done", ""),
        ("zsh", BlockIntent::Case) => (" in", "esac", ""),
        _ => (default_open, default_close, default_transition),
    };

    ExpectedRendererEvents {
        indent,
        statement_end,
        block_open,
        block_close,
        branch_transition,
    }
}

#[test]
fn every_builtin_owns_complete_renderer_events() {
    for descriptor in languages_registry::BUILT_IN_LANGUAGES {
        let language = descriptor.adapter();
        for case in RENDERER_INTENT_CASES {
            let expected = expected_renderer_events(descriptor.id, case.intent);
            let context = format!("{} {:?}", descriptor.id, case.intent);
            assert_eq!(language.indent_unit(), expected.indent, "{context}");
            assert_eq!(
                language.render_statement_end().unwrap(),
                expected.statement_end,
                "{context}"
            );
            assert_eq!(
                language
                    .render_block_open(case.intent, case.condition)
                    .unwrap(),
                expected.block_open,
                "{context}"
            );
            assert_eq!(
                language
                    .render_block_close(case.intent, case.condition)
                    .unwrap(),
                expected.block_close,
                "{context}"
            );
            assert_eq!(
                language
                    .render_branch_transition(case.intent, case.condition)
                    .unwrap(),
                expected.branch_transition,
                "{context}"
            );
        }
    }
}

fn renderer_intent_block(
    case: RendererIntentCase,
    include_transition: bool,
    soft_break: bool,
) -> CodeBlock {
    let mut block = CodeBlock::builder();
    block.begin_control_flow_with_intent(case.intent, case.condition, ());
    if soft_break {
        block.add_statement("call(alpha,%Wbeta)", ());
    } else {
        block.add_statement("call(alpha, beta)", ());
    }
    if include_transition {
        block.next_control_flow_with_intent(BlockIntent::Else, "else", ());
        block.add_statement("fallback()", ());
    }
    block.end_control_flow();
    block.build().unwrap()
}

fn expected_renderer_intent_output(
    language: &str,
    case: RendererIntentCase,
    include_transition: bool,
    indent: &str,
) -> String {
    let events = expected_renderer_events(language, case.intent);
    let rendered_close = if language == "cpp" && case.intent == BlockIntent::Lambda {
        format!("{};", events.block_close)
    } else {
        events.block_close.to_string()
    };
    let close_tail = if language == "ocaml" && rendered_close.is_empty() {
        String::new()
    } else {
        format!("{rendered_close}\n")
    };
    if include_transition {
        let incoming = expected_renderer_events(language, BlockIntent::Else);
        format!(
            "{}{}\n{}call(alpha, beta){}\n{}else{}\n{}fallback(){}\n{}",
            case.condition,
            events.block_open,
            indent,
            events.statement_end,
            events.branch_transition,
            incoming.block_open,
            indent,
            events.statement_end,
            close_tail,
        )
    } else {
        format!(
            "{}{}\n{}call(alpha, beta){}\n{}",
            case.condition, events.block_open, indent, events.statement_end, close_tail,
        )
    }
}

#[test]
fn every_builtin_renders_the_exact_intent_matrix_on_both_adapters() {
    for descriptor in languages_registry::BUILT_IN_LANGUAGES {
        let language = descriptor.adapter();
        for case in RENDERER_INTENT_CASES {
            for include_transition in [false, true] {
                let expected = expected_renderer_intent_output(
                    descriptor.id,
                    *case,
                    include_transition,
                    expected_renderer_events(descriptor.id, case.intent).indent,
                );
                let context = format!(
                    "{} {:?} transition={include_transition}",
                    descriptor.id, case.intent
                );
                let direct = renderer_intent_block(*case, include_transition, false)
                    .render_standalone(language.as_ref(), 240)
                    .unwrap();
                assert_eq!(direct, expected, "direct {context}");

                let layout = renderer_intent_block(*case, include_transition, true)
                    .render_standalone(language.as_ref(), 240)
                    .unwrap();
                assert_eq!(layout, expected, "layout {context}");
            }
        }
    }
}

#[test]
fn every_builtin_renders_language_owned_non_default_indentation() {
    const SENTINEL_INDENT: &str = "--->";
    let case = RendererIntentCase {
        intent: BlockIntent::If,
        condition: "if ready",
    };

    for descriptor in languages_registry::BUILT_IN_LANGUAGES {
        let language = descriptor.adapter_with_indent(SENTINEL_INDENT);
        let expected = expected_renderer_intent_output(descriptor.id, case, true, SENTINEL_INDENT);

        assert_eq!(language.indent_unit(), SENTINEL_INDENT, "{}", descriptor.id);
        assert_eq!(
            renderer_intent_block(case, true, false)
                .render_standalone(language.as_ref(), 240)
                .unwrap(),
            expected,
            "direct {}",
            descriptor.id,
        );
        assert_eq!(
            renderer_intent_block(case, true, true)
                .render_standalone(language.as_ref(), 240)
                .unwrap(),
            expected,
            "layout {}",
            descriptor.id,
        );
    }
}

#[test]
fn every_builtin_preserves_unicode_comments_on_direct_and_layout_paths() {
    for descriptor in languages_registry::BUILT_IN_LANGUAGES {
        for (label, language) in [
            ("default", descriptor.adapter()),
            ("tab", descriptor.adapter_with_indent("\t")),
        ] {
            let expected = format!(
                "{}{} Unicode café 世界{}",
                language.indent_unit(),
                language.line_comment_prefix(),
                language.line_comment_suffix(),
            );
            let direct = CodeBlock::of("%>%R%<", (CommentArg("Unicode café 世界".to_string()),))
                .unwrap()
                .render_standalone(language.as_ref(), 240)
                .unwrap();
            assert_eq!(direct, expected, "direct {label} {}", descriptor.id);

            let layout = CodeBlock::of(
                "%>%R%Wtail%<",
                (CommentArg("Unicode café 世界".to_string()),),
            )
            .unwrap()
            .render_standalone(language.as_ref(), 240)
            .unwrap();
            assert!(
                layout.starts_with(&expected),
                "layout {label} {}: {layout:?}",
                descriptor.id
            );
            assert!(
                layout.contains("tail"),
                "layout {label} {} lost trailing content: {layout:?}",
                descriptor.id
            );
        }
    }
}

fn nested_coupled_layout_block() -> CodeBlock {
    let inner = CodeBlock::of("inner[alpha%Wbeta", ())
        .unwrap()
        .__sigil_coupled_layout("]", TrailingCommaPolicy::Never, false);
    CodeBlock::of("outer(%L", (inner,))
        .unwrap()
        .__sigil_coupled_layout(")", TrailingCommaPolicy::Never, false)
}

#[test]
fn every_builtin_preserves_nested_coupled_layout_custom_indentation() {
    for descriptor in languages_registry::BUILT_IN_LANGUAGES {
        let flat = nested_coupled_layout_block()
            .render_standalone(descriptor.adapter().as_ref(), 240)
            .unwrap();
        assert_eq!(flat, "outer(inner[alpha beta])", "flat {}", descriptor.id);

        let custom = nested_coupled_layout_block()
            .render_standalone(descriptor.adapter_with_indent("--->").as_ref(), 12)
            .unwrap();
        assert!(
            custom.contains("outer"),
            "custom {}: {custom:?}",
            descriptor.id
        );
        assert!(
            custom.contains("inner"),
            "custom {}: {custom:?}",
            descriptor.id
        );
        assert!(
            custom.contains('\n'),
            "custom {} did not break",
            descriptor.id
        );
        for line in custom.lines().skip(1).filter(|line| !line.is_empty()) {
            if matches!(line.trim(), ")" | "]") {
                continue;
            }
            assert!(
                line.starts_with("--->"),
                "custom {} leaked continuation indentation: {custom:?}",
                descriptor.id
            );
        }
        assert!(
            !custom.contains("\n    "),
            "custom {} leaked four-space indentation: {custom:?}",
            descriptor.id
        );
    }
}

#[test]
fn every_builtin_preserves_tabular_alignment_across_default_tab_and_custom_indents() {
    use sigil_stitch::code_node::{TabColumnKind, TabRowMode};

    let make_row = |name: &str, ty: Option<&str>, rhs: &str| {
        let mut row = CodeBlock::builder();
        row.add("%L", name);
        row.add_code(CodeBlock::__sigil_tab_column(TabColumnKind::Space));
        if let Some(ty) = ty {
            row.add("%L", ty);
            row.add_code(CodeBlock::__sigil_tab_column(TabColumnKind::Space));
        } else {
            row.add_code(CodeBlock::__sigil_tab_column(TabColumnKind::OptionalSpacer));
        }
        row.add("= %L", rhs);
        CodeBlock::__sigil_tab_row(TabRowMode::FlushAfterMultiline, row.build().unwrap())
    };

    let mut block = CodeBlock::builder();
    block.add("%>", ());
    block.add_code(make_row("a", None, "1"));
    block.add_line();
    block.add_code(make_row("longName", Some("int"), "2"));
    block.add_line();
    block.add("%<", ());
    let block = block.build().unwrap();

    for descriptor in languages_registry::BUILT_IN_LANGUAGES {
        for (label, language) in [
            ("default", descriptor.adapter()),
            ("tab", descriptor.adapter_with_indent("\t")),
            ("custom", descriptor.adapter_with_indent("--->")),
        ] {
            let indent = language.indent_unit();
            let expected = format!("{indent}a            = 1\n{indent}longName int = 2\n");
            let rendered = block.render_standalone(language.as_ref(), 80).unwrap();
            assert_eq!(rendered, expected, "{label} {}", descriptor.id);
        }
    }
}
#[derive(Debug)]
struct CompleteExternalRenderer;

impl RendererLang for CompleteExternalRenderer {
    fn file_extension(&self) -> &str {
        "complete"
    }

    fn line_comment_prefix(&self) -> &str {
        "//"
    }

    fn indent_unit(&self) -> &str {
        "--"
    }

    fn render_statement_end(&self) -> Result<&str, SigilStitchError> {
        Ok(";")
    }

    fn render_block_open(
        &self,
        _intent: BlockIntent,
        _condition: &str,
    ) -> Result<&str, SigilStitchError> {
        Ok("<")
    }

    fn render_block_close(
        &self,
        _intent: BlockIntent,
        _condition: &str,
    ) -> Result<&str, SigilStitchError> {
        Ok(">")
    }

    fn render_branch_transition(
        &self,
        _intent: BlockIntent,
        _condition: &str,
    ) -> Result<String, SigilStitchError> {
        Ok("> ".to_string())
    }
}

impl CodeLang for CompleteExternalRenderer {}

fn complete_external_renderer_block(soft_break: bool) -> CodeBlock {
    let mut block = CodeBlock::builder();
    block.add_statement("first", ());
    block.begin_control_flow_with_intent(BlockIntent::If, "if ready", ());
    if soft_break {
        block.add_statement("call(%Wvalue)", ());
    } else {
        block.add_statement("call( value)", ());
    }
    block.next_control_flow("else", ());
    block.add_statement("second", ());
    block.end_control_flow();
    block.build().unwrap()
}

#[test]
fn complete_external_renderer_uses_only_language_owned_events() {
    let language = CompleteExternalRenderer;
    let direct = complete_external_renderer_block(false)
        .render_standalone(&language, 120)
        .unwrap();
    let layout = complete_external_renderer_block(true)
        .render_standalone(&language, 120)
        .unwrap();
    assert_eq!(layout, direct);
    assert_eq!(
        direct,
        "first;\nif ready<\n--call( value);\n> else<\n--second;\n>\n"
    );

    let narrow = complete_external_renderer_block(true)
        .render_standalone(&language, 8)
        .unwrap();
    assert!(narrow.contains("call(\n--value)"), "{narrow}");
}

#[derive(Debug)]
struct RecordingExternalRenderer {
    events: Rc<RefCell<Vec<RenderEvent>>>,
}

impl RendererLang for RecordingExternalRenderer {
    fn file_extension(&self) -> &str {
        "recording"
    }

    fn line_comment_prefix(&self) -> &str {
        "//"
    }

    fn indent_unit(&self) -> &str {
        "  "
    }

    fn render_statement_end(&self) -> Result<&str, SigilStitchError> {
        self.events.borrow_mut().push(RenderEvent::StatementEnd);
        Ok(";")
    }

    fn render_block_open(
        &self,
        _intent: BlockIntent,
        _condition: &str,
    ) -> Result<&str, SigilStitchError> {
        self.events.borrow_mut().push(RenderEvent::BlockOpen);
        Ok(" {")
    }

    fn render_block_close(
        &self,
        _intent: BlockIntent,
        _condition: &str,
    ) -> Result<&str, SigilStitchError> {
        self.events.borrow_mut().push(RenderEvent::BlockClose);
        Ok("}")
    }

    fn render_branch_transition(
        &self,
        _intent: BlockIntent,
        _condition: &str,
    ) -> Result<String, SigilStitchError> {
        self.events.borrow_mut().push(RenderEvent::BranchTransition);
        Ok("} ".to_string())
    }
}

impl CodeLang for RecordingExternalRenderer {}

fn recorded_branch(label: &str, soft_break: bool) -> CodeBlock {
    let condition = if soft_break {
        format!("{label}%Wcondition")
    } else {
        format!("{label} condition")
    };
    let mut block = CodeBlock::builder();
    block.begin_control_flow_with_intent(BlockIntent::If, &condition, ());
    block.add_statement("first", ());
    block.next_control_flow_with_intent(BlockIntent::Else, "else", ());
    block.add_statement("second", ());
    block.end_control_flow();
    block.build().unwrap()
}

fn nested_and_sequenced_event_block(soft_break: bool) -> CodeBlock {
    let nested = recorded_branch("nested", soft_break);
    let mut sequenced = recorded_branch("sequence", false);
    let sequence_nodes = std::mem::take(sequenced.nodes_mut());

    let mut root = CodeBlock::builder();
    root.add_code(nested);
    let mut root = root.build().unwrap();
    root.nodes_mut().push(CodeNode::Sequence(sequence_nodes));
    root
}

#[test]
fn public_nested_and_sequence_blocks_preserve_renderer_event_order() {
    let expected_events = [
        RenderEvent::BlockOpen,
        RenderEvent::StatementEnd,
        RenderEvent::BranchTransition,
        RenderEvent::BlockOpen,
        RenderEvent::StatementEnd,
        RenderEvent::BlockClose,
        RenderEvent::BlockOpen,
        RenderEvent::StatementEnd,
        RenderEvent::BranchTransition,
        RenderEvent::BlockOpen,
        RenderEvent::StatementEnd,
        RenderEvent::BlockClose,
    ];
    let expected_wide = "nested condition {\n  first;\n} else {\n  second;\n}\nsequence condition {\n  first;\n} else {\n  second;\n}\n";
    let events = Rc::new(RefCell::new(Vec::new()));
    let language = RecordingExternalRenderer {
        events: events.clone(),
    };

    assert_eq!(
        nested_and_sequenced_event_block(false)
            .render_standalone(&language, 80)
            .unwrap(),
        expected_wide,
    );
    assert_eq!(events.borrow().as_slice(), expected_events);

    events.borrow_mut().clear();
    let layout = nested_and_sequenced_event_block(true);
    assert_eq!(
        layout.render_standalone(&language, 80).unwrap(),
        expected_wide,
    );
    assert_eq!(events.borrow().as_slice(), expected_events);

    events.borrow_mut().clear();
    assert_eq!(
        layout.render_standalone(&language, 10).unwrap(),
        "nested\ncondition {\n  first;\n} else {\n  second;\n}\nsequence condition {\n  first;\n} else {\n  second;\n}\n",
    );
    assert_eq!(events.borrow().as_slice(), expected_events);
}

#[derive(Debug)]
struct FailingExternalRenderer {
    events: Rc<RefCell<Vec<RenderEvent>>>,
    failing_event: RenderEvent,
}

impl FailingExternalRenderer {
    fn record(&self, event: RenderEvent) -> Result<(), SigilStitchError> {
        self.events.borrow_mut().push(event);
        if self.failing_event == event {
            Err(RenderError::EventRejected {
                language: self.file_extension().to_owned(),
                event,
                reason: "intentional renderer event failure".to_owned(),
            }
            .into())
        } else {
            Ok(())
        }
    }
}

impl RendererLang for FailingExternalRenderer {
    fn file_extension(&self) -> &str {
        "failing"
    }

    fn line_comment_prefix(&self) -> &str {
        "//"
    }

    fn indent_unit(&self) -> &str {
        "  "
    }

    fn render_statement_end(&self) -> Result<&str, SigilStitchError> {
        self.record(RenderEvent::StatementEnd)?;
        Ok(";")
    }

    fn render_block_open(
        &self,
        _intent: BlockIntent,
        _condition: &str,
    ) -> Result<&str, SigilStitchError> {
        self.record(RenderEvent::BlockOpen)?;
        Ok(" {")
    }

    fn render_block_close(
        &self,
        _intent: BlockIntent,
        _condition: &str,
    ) -> Result<&str, SigilStitchError> {
        self.record(RenderEvent::BlockClose)?;
        Ok("}")
    }

    fn render_branch_transition(
        &self,
        _intent: BlockIntent,
        _condition: &str,
    ) -> Result<String, SigilStitchError> {
        self.record(RenderEvent::BranchTransition)?;
        Ok("} ".to_string())
    }
}

impl CodeLang for FailingExternalRenderer {}

fn fallible_renderer_event_block(soft_break: bool) -> CodeBlock {
    let mut block = CodeBlock::builder();
    if soft_break {
        block.add("prefix%W", ());
    } else {
        block.add("prefix ", ());
    }
    block.add_statement("before", ());
    block.begin_control_flow_with_intent(BlockIntent::If, "if ready", ());
    block.next_control_flow_with_intent(BlockIntent::Else, "else", ());
    block.end_control_flow();
    block.build().unwrap()
}

#[test]
fn public_rendering_stops_at_the_first_renderer_event_failure() {
    for soft_break in [false, true] {
        for (failing_event, expected_events) in [
            (RenderEvent::StatementEnd, vec![RenderEvent::StatementEnd]),
            (
                RenderEvent::BlockOpen,
                vec![RenderEvent::StatementEnd, RenderEvent::BlockOpen],
            ),
            (
                RenderEvent::BranchTransition,
                vec![
                    RenderEvent::StatementEnd,
                    RenderEvent::BlockOpen,
                    RenderEvent::BranchTransition,
                ],
            ),
            (
                RenderEvent::BlockClose,
                vec![
                    RenderEvent::StatementEnd,
                    RenderEvent::BlockOpen,
                    RenderEvent::BranchTransition,
                    RenderEvent::BlockOpen,
                    RenderEvent::BlockClose,
                ],
            ),
        ] {
            let events = Rc::new(RefCell::new(Vec::new()));
            let language = FailingExternalRenderer {
                events: events.clone(),
                failing_event,
            };

            assert_eq!(
                fallible_renderer_event_block(soft_break).render_standalone(&language, 80),
                Err(RenderError::EventRejected {
                    language: "failing".to_owned(),
                    event: failing_event,
                    reason: "intentional renderer event failure".to_owned(),
                }
                .into())
            );
            assert_eq!(events.borrow().as_slice(), expected_events);
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum TypeNameExampleKind {
    Importable,
    QualifiedImportable,
    Primitive,
    Parameter,
    Array,
    ReadonlyArray,
    Application,
    Union,
    Intersection,
    Pointer,
    Slice,
    Map,
    Optional,
    Tuple,
    UnitTuple,
    Reference,
    MutableReference,
    LifetimeReference,
    AssociatedType,
    QualifiedAssociatedType,
    ImplTrait,
    DynTrait,
    Wildcard,
    UpperWildcard,
    LowerWildcard,
    Callable,
    Raw,
    StringLiteral,
    IntegerLiteral,
    StructuralObject,
    EmptyStructuralObject,
}

struct TypeNameExample {
    kind: TypeNameExampleKind,
    label: &'static str,
    value: TypeName,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum ExpectedTypeName {
    Output(&'static str),
    Unsupported,
}

const EXPECTED_TYPE_NAME_LANGUAGES: [&str; 20] = [
    "bash",
    "c",
    "cpp",
    "csharp",
    "dart",
    "go",
    "haskell",
    "java",
    "javascript",
    "kotlin",
    "lua",
    "ocaml",
    "php",
    "python",
    "ruby",
    "rust",
    "scala",
    "swift",
    "typescript",
    "zsh",
];

fn output_for(language: &str, supported: &[(&str, &'static str)]) -> ExpectedTypeName {
    supported
        .iter()
        .find_map(|(id, output)| (*id == language).then_some(ExpectedTypeName::Output(output)))
        .unwrap_or(ExpectedTypeName::Unsupported)
}

fn expected_type_name(language: &str, kind: TypeNameExampleKind) -> ExpectedTypeName {
    use ExpectedTypeName::{Output, Unsupported};
    use TypeNameExampleKind::*;

    assert!(
        EXPECTED_TYPE_NAME_LANGUAGES.contains(&language),
        "add exact TypeName expectations for {language}"
    );

    match kind {
        Importable => match language {
            "go" => Output("example.module.Imported"),
            _ => Output("Imported"),
        },
        QualifiedImportable => match language {
            "cpp" | "ruby" | "rust" => Output("example.module::Qualified"),
            "php" => Output("example.module\\Qualified"),
            "bash" | "c" | "javascript" | "zsh" => Unsupported,
            _ => Output("example.module.Qualified"),
        },
        Primitive => Output("Value"),
        Array => output_for(
            language,
            &[
                ("cpp", "std::vector<Value>"),
                ("csharp", "List<Value>"),
                ("dart", "List<Value>"),
                ("go", "[]Value"),
                ("haskell", "[Value]"),
                ("java", "List<Value>"),
                ("kotlin", "Array<Value>"),
                ("ocaml", "Value array"),
                ("python", "list[Value]"),
                ("rust", "Vec<Value>"),
                ("scala", "Array[Value]"),
                ("swift", "[Value]"),
                ("typescript", "Value[]"),
            ],
        ),
        ReadonlyArray => output_for(
            language,
            &[
                ("cpp", "const std::vector<Value>"),
                ("csharp", "IReadOnlyList<Value>"),
                ("haskell", "[Value]"),
                ("kotlin", "List<Value>"),
                ("ocaml", "Value list"),
                ("scala", "IArray[Value]"),
                ("typescript", "readonly Value[]"),
            ],
        ),
        Parameter => output_for(
            language,
            &[
                ("c", "Value"),
                ("cpp", "Value"),
                ("csharp", "Value"),
                ("dart", "Value"),
                ("go", "Value"),
                ("haskell", "Value"),
                ("java", "Value"),
                ("kotlin", "Value"),
                ("ocaml", "Value"),
                ("php", "Value"),
                ("python", "Value"),
                ("rust", "Value"),
                ("scala", "Value"),
                ("swift", "Value"),
                ("typescript", "Value"),
            ],
        ),
        Application => output_for(
            language,
            &[
                ("cpp", "Value<Item>"),
                ("csharp", "Value<Item>"),
                ("dart", "Value<Item>"),
                ("go", "Value[Item]"),
                ("haskell", "Value Item"),
                ("java", "Value<Item>"),
                ("kotlin", "Value<Item>"),
                ("ocaml", "Item Value"),
                ("python", "Value[Item]"),
                ("rust", "Value<Item>"),
                ("scala", "Value[Item]"),
                ("swift", "Value<Item>"),
                ("typescript", "Value<Item>"),
            ],
        ),
        Union => output_for(
            language,
            &[
                ("php", "Value|Other"),
                ("python", "Value | Other"),
                ("scala", "Value | Other"),
                ("typescript", "Value | Other"),
            ],
        ),
        Intersection => output_for(
            language,
            &[
                ("php", "Value&Other"),
                ("scala", "Value & Other"),
                ("swift", "Value & Other"),
                ("typescript", "Value & Other"),
            ],
        ),
        Pointer => output_for(
            language,
            &[
                ("c", "Value*"),
                ("cpp", "Value*"),
                ("csharp", "Value*"),
                ("go", "*Value"),
                ("rust", "*const Value"),
            ],
        ),
        Slice => output_for(language, &[("go", "[]Value"), ("rust", "&[Value]")]),
        Map => output_for(
            language,
            &[
                ("cpp", "std::map<Key, Value>"),
                ("dart", "Map<Key, Value>"),
                ("go", "map[Key]Value"),
                ("haskell", "Map Key Value"),
                ("java", "Map<Key, Value>"),
                ("kotlin", "Map<Key, Value>"),
                ("ocaml", "(Key, Value) Hashtbl.t"),
                ("python", "dict[Key, Value]"),
                ("rust", "HashMap<Key, Value>"),
                ("scala", "Map[Key, Value]"),
                ("swift", "[Key: Value]"),
                ("typescript", "Record<Key, Value>"),
            ],
        ),
        Optional => output_for(
            language,
            &[
                ("c", "Value*"),
                ("cpp", "std::optional<Value>"),
                ("csharp", "Value?"),
                ("dart", "Value?"),
                ("go", "*Value"),
                ("haskell", "Maybe Value"),
                ("java", "Optional<Value>"),
                ("kotlin", "Value?"),
                ("ocaml", "Value option"),
                ("php", "?Value"),
                ("python", "Value | None"),
                ("rust", "Option<Value>"),
                ("scala", "Option[Value]"),
                ("swift", "Value?"),
                ("typescript", "Value | null"),
            ],
        ),
        Tuple => output_for(
            language,
            &[
                ("cpp", "std::tuple<Value, Other>"),
                ("csharp", "(Value, Other)"),
                ("dart", "(Value, Other)"),
                ("haskell", "(Value, Other)"),
                ("ocaml", "Value * Other"),
                ("python", "tuple[Value, Other]"),
                ("rust", "(Value, Other)"),
                ("scala", "(Value, Other)"),
                ("swift", "(Value, Other)"),
                ("typescript", "[Value, Other]"),
            ],
        ),
        UnitTuple => output_for(
            language,
            &[
                ("cpp", "std::tuple<>"),
                ("dart", "()"),
                ("haskell", "()"),
                ("ocaml", "unit"),
                ("python", "tuple[()]"),
                ("rust", "()"),
                ("scala", "Unit"),
                ("swift", "()"),
                ("typescript", "[]"),
            ],
        ),
        Reference => output_for(
            language,
            &[
                ("c", "const Value*"),
                ("cpp", "const Value&"),
                ("rust", "&Value"),
            ],
        ),
        MutableReference => output_for(
            language,
            &[
                ("c", "Value*"),
                ("cpp", "Value&"),
                ("ocaml", "Value ref"),
                ("rust", "&mut Value"),
            ],
        ),
        LifetimeReference => output_for(language, &[("rust", "&'a Value")]),
        AssociatedType => output_for(
            language,
            &[
                ("cpp", "Value::Item"),
                ("csharp", "Value.Item"),
                ("java", "Value.Item"),
                ("kotlin", "Value.Item"),
                ("python", "Value.Item"),
                ("rust", "Value::Item"),
                ("scala", "Value.Item"),
                ("swift", "Value.Item"),
                ("typescript", "Value['Item']"),
            ],
        ),
        QualifiedAssociatedType => output_for(language, &[("rust", "<Value as Iterable>::Item")]),
        ImplTrait => output_for(
            language,
            &[
                ("rust", "impl Value + Other"),
                ("swift", "some Value & Other"),
            ],
        ),
        DynTrait => output_for(
            language,
            &[
                ("rust", "dyn Value + Other"),
                ("swift", "any Value & Other"),
            ],
        ),
        Wildcard => output_for(
            language,
            &[
                ("go", "any"),
                ("java", "?"),
                ("kotlin", "*"),
                ("rust", "_"),
                ("scala", "?"),
            ],
        ),
        UpperWildcard => output_for(
            language,
            &[
                ("java", "? extends Value"),
                ("kotlin", "out Value"),
                ("scala", "? <: Value"),
            ],
        ),
        LowerWildcard => output_for(
            language,
            &[
                ("java", "? super Value"),
                ("kotlin", "in Value"),
                ("scala", "? >: Value"),
            ],
        ),
        Callable => output_for(
            language,
            &[
                ("cpp", "std::function<Result(Value, Other)>"),
                ("dart", "Result Function(Value, Other)"),
                ("go", "func(Value, Other) Result"),
                ("haskell", "Value -> Other -> Result"),
                ("kotlin", "(Value, Other) -> Result"),
                ("ocaml", "Value -> Other -> Result"),
                ("python", "Callable[[Value, Other], Result]"),
                ("rust", "fn(Value, Other) -> Result"),
                ("scala", "(Value, Other) => Result"),
                ("swift", "(Value, Other) -> Result"),
                ("typescript", "(arg0: Value, arg1: Other) => Result"),
            ],
        ),
        Raw => Output("TargetSpecific"),
        StringLiteral => output_for(
            language,
            &[
                ("python", "Literal[\"active\"]"),
                ("typescript", "'active'"),
            ],
        ),
        IntegerLiteral => output_for(
            language,
            &[
                ("python", "Literal[200]"),
                ("scala", "200"),
                ("typescript", "200"),
            ],
        ),
        StructuralObject => output_for(
            language,
            &[("typescript", "{ status: 201; value(): Value }")],
        ),
        EmptyStructuralObject => output_for(language, &[("typescript", "{}")]),
    }
}

fn every_existing_type_name_variant() -> Vec<TypeNameExample> {
    use TypeNameExampleKind::*;

    let value = || TypeName::primitive("Value");
    vec![
        TypeNameExample {
            kind: Importable,
            label: "importable",
            value: TypeName::importable_type("example.module", "Imported"),
        },
        TypeNameExample {
            kind: QualifiedImportable,
            label: "qualified importable",
            value: TypeName::qualified("example.module", "Qualified"),
        },
        TypeNameExample {
            kind: Primitive,
            label: "primitive",
            value: value(),
        },
        TypeNameExample {
            kind: Parameter,
            label: "parameter reference",
            value: TypeName::parameter("Value"),
        },
        TypeNameExample {
            kind: Application,
            label: "type application",
            value: TypeName::application(
                value(),
                vec![sigil_stitch::prelude::TypeArgument::Single(
                    TypeName::primitive("Item"),
                )],
            ),
        },
        TypeNameExample {
            kind: Callable,
            label: "callable sequence",
            value: TypeName::callable(
                vec![value(), TypeName::primitive("Other")]
                    .into_iter()
                    .map(|type_name| sigil_stitch::prelude::CallableParam::Single {
                        name: None,
                        type_name,
                        presence: sigil_stitch::prelude::CallableParamPresence::Required,
                    })
                    .collect(),
                vec![TypeName::primitive("Result")],
            ),
        },
        TypeNameExample {
            kind: Array,
            label: "array",
            value: TypeName::array(value()),
        },
        TypeNameExample {
            kind: ReadonlyArray,
            label: "readonly array",
            value: TypeName::readonly_array(value()),
        },
        TypeNameExample {
            kind: Union,
            label: "union",
            value: TypeName::union(vec![value(), TypeName::primitive("Other")]),
        },
        TypeNameExample {
            kind: Intersection,
            label: "intersection",
            value: TypeName::intersection(vec![value(), TypeName::primitive("Other")]),
        },
        TypeNameExample {
            kind: Pointer,
            label: "pointer",
            value: TypeName::pointer(value()),
        },
        TypeNameExample {
            kind: Slice,
            label: "slice",
            value: TypeName::slice(value()),
        },
        TypeNameExample {
            kind: Map,
            label: "map",
            value: TypeName::map(TypeName::primitive("Key"), value()),
        },
        TypeNameExample {
            kind: Optional,
            label: "optional",
            value: TypeName::optional(value()),
        },
        TypeNameExample {
            kind: Tuple,
            label: "tuple",
            value: TypeName::tuple(vec![value(), TypeName::primitive("Other")]),
        },
        TypeNameExample {
            kind: UnitTuple,
            label: "unit tuple",
            value: TypeName::unit(),
        },
        TypeNameExample {
            kind: Reference,
            label: "reference",
            value: TypeName::reference(value()),
        },
        TypeNameExample {
            kind: MutableReference,
            label: "mutable reference",
            value: TypeName::reference_mut(value()),
        },
        TypeNameExample {
            kind: LifetimeReference,
            label: "lifetime reference",
            value: TypeName::reference_with_lifetime(value(), "'a"),
        },
        TypeNameExample {
            kind: AssociatedType,
            label: "associated type",
            value: TypeName::associated_type(value(), None, "Item"),
        },
        TypeNameExample {
            kind: QualifiedAssociatedType,
            label: "qualified associated type",
            value: TypeName::associated_type(
                value(),
                Some(TypeName::primitive("Iterable")),
                "Item",
            ),
        },
        TypeNameExample {
            kind: ImplTrait,
            label: "impl trait",
            value: TypeName::impl_trait(vec![value(), TypeName::primitive("Other")]),
        },
        TypeNameExample {
            kind: DynTrait,
            label: "dyn trait",
            value: TypeName::dyn_trait(vec![value(), TypeName::primitive("Other")]),
        },
        TypeNameExample {
            kind: Wildcard,
            label: "wildcard",
            value: TypeName::wildcard(),
        },
        TypeNameExample {
            kind: UpperWildcard,
            label: "upper wildcard",
            value: TypeName::wildcard_extends(value()),
        },
        TypeNameExample {
            kind: LowerWildcard,
            label: "lower wildcard",
            value: TypeName::wildcard_super(value()),
        },
        TypeNameExample {
            kind: Raw,
            label: "raw",
            value: TypeName::raw("TargetSpecific"),
        },
        TypeNameExample {
            kind: StringLiteral,
            label: "string literal",
            value: TypeName::string_literal("active"),
        },
        TypeNameExample {
            kind: IntegerLiteral,
            label: "integer literal",
            value: TypeName::integer_literal("200"),
        },
        TypeNameExample {
            kind: StructuralObject,
            label: "structural object",
            value: TypeName::structural_object(vec![
                sigil_stitch::prelude::StructuralObjectMember::property(
                    "status",
                    TypeName::integer_literal("201"),
                ),
                sigil_stitch::prelude::StructuralObjectMember::method(
                    "value",
                    vec![],
                    vec![value()],
                ),
            ]),
        },
        TypeNameExample {
            kind: EmptyStructuralObject,
            label: "empty structural object",
            value: TypeName::structural_object(vec![]),
        },
    ]
}

#[test]
fn every_builtin_decides_every_existing_type_name_variant_on_both_adapter_paths() {
    assert_eq!(
        languages_registry::BUILT_IN_LANGUAGES.map(|language| language.id),
        EXPECTED_TYPE_NAME_LANGUAGES,
        "the exact TypeName table must name every built-in language"
    );

    for descriptor in languages_registry::BUILT_IN_LANGUAGES {
        let language = descriptor.adapter();
        for example in every_existing_type_name_variant() {
            let expected = expected_type_name(descriptor.id, example.kind);
            let direct = CodeBlock::of("%T", (example.value.clone(),)).unwrap();
            let layout = CodeBlock::of("type:%W%T", (example.value,)).unwrap();
            let direct_result = direct.render_standalone(language.as_ref(), 240);
            let wide_layout_result = layout.render_standalone(language.as_ref(), 240);
            let narrow_layout_result = layout.render_standalone(language.as_ref(), 8);

            match (
                expected,
                direct_result,
                wide_layout_result,
                narrow_layout_result,
            ) {
                (
                    ExpectedTypeName::Output(expected),
                    Ok(direct_output),
                    Ok(wide_layout_output),
                    Ok(narrow_layout_output),
                ) => {
                    assert_eq!(
                        direct_output, expected,
                        "{} emitted the wrong exact {} grammar",
                        descriptor.id, example.label
                    );
                    assert_eq!(
                        wide_layout_output,
                        format!("type: {expected}"),
                        "{} changed {} on the wide layout path",
                        descriptor.id,
                        example.label
                    );
                    assert!(
                        narrow_layout_output.starts_with("type:"),
                        "{} lost the {} layout-renderer prefix: {narrow_layout_output:?}",
                        descriptor.id,
                        example.label
                    );
                }
                (
                    ExpectedTypeName::Unsupported,
                    Err(SigilStitchError::SourcePreparation {
                        source:
                            SourcePreparationError::UnsupportedTypeName {
                                reason: direct_reason,
                                ..
                            },
                    }),
                    Err(SigilStitchError::SourcePreparation {
                        source:
                            SourcePreparationError::UnsupportedTypeName {
                                reason: wide_reason,
                                ..
                            },
                    }),
                    Err(SigilStitchError::SourcePreparation {
                        source:
                            SourcePreparationError::UnsupportedTypeName {
                                reason: narrow_reason,
                                ..
                            },
                    }),
                ) => {
                    assert!(!direct_reason.trim().is_empty());
                    assert_eq!(wide_reason, direct_reason);
                    assert_eq!(narrow_reason, direct_reason);
                }
                (expected, direct, wide, narrow) => panic!(
                    "{} disagreed with the exact {} expectation {expected:?}:\ndirect: {direct:?}\nwide layout: {wide:?}\nnarrow layout: {narrow:?}",
                    descriptor.id, example.label
                ),
            }
        }
    }
}

#[test]
fn primitive_type_spellings_reject_unicode_line_separators_while_raw_preserves_them() {
    let language = sigil_stitch::lang::typescript::TypeScript::new();

    for separator in ['\u{2028}', '\u{2029}'] {
        let spelling = format!("Before{separator}After");
        let primitive = CodeBlock::of("%T", (TypeName::primitive(&spelling),)).unwrap();
        assert!(matches!(
            primitive.render_standalone(&language, 80).unwrap_err().source_preparation(),
            Some(SourcePreparationError::InvalidTypeName { reason, .. })
                if reason.contains("line break")
        ));

        let raw = CodeBlock::of("%T", (TypeName::raw(&spelling),)).unwrap();
        assert_eq!(raw.render_standalone(&language, 80).unwrap(), spelling);
    }
}

#[test]
fn every_builtin_validates_resolved_aliases_against_its_import_form() {
    const ALIAS_CAPABLE: &[&str] = &[
        "go",
        "haskell",
        "javascript",
        "lua",
        "php",
        "python",
        "rust",
        "typescript",
    ];
    const SIDE_EFFECT_UNSUPPORTED: &[&str] = &[
        "csharp", "haskell", "java", "kotlin", "ocaml", "php", "scala",
    ];
    const WILDCARD_UNSUPPORTED: &[&str] = &["lua", "php"];

    for descriptor in languages_registry::BUILT_IN_LANGUAGES {
        let language = descriptor.adapter();
        let valid_alias = ImportGroup::from(vec![ImportEntry {
            module: "example.module".to_string(),
            name: "Imported".to_string(),
            alias: Some("ValidAlias".to_string()),
            is_type_only: true,
            is_side_effect: false,
            is_wildcard: false,
        }]);
        assert_eq!(
            language.validate_resolved_imports(&valid_alias).is_ok(),
            ALIAS_CAPABLE.contains(&descriptor.id),
            ".{} resolved-import validation disagrees with its import form",
            descriptor.extension
        );

        let invalid_alias = ImportGroup::from(vec![ImportEntry {
            alias: Some("not-valid".to_string()),
            ..valid_alias.entries()[0].clone()
        }]);
        assert!(
            language.validate_resolved_imports(&invalid_alias).is_err(),
            ".{} accepted an invalid resolved alias",
            descriptor.extension
        );

        let dollar_alias = ImportGroup::from(vec![ImportEntry {
            alias: Some("$Alias".to_string()),
            ..valid_alias.entries()[0].clone()
        }]);
        assert_eq!(
            language.validate_resolved_imports(&dollar_alias).is_ok(),
            matches!(descriptor.id, "javascript" | "typescript"),
            ".{} applied another target's dollar-identifier grammar",
            descriptor.extension
        );

        let reserved_alias = ImportGroup::from(vec![ImportEntry {
            alias: Some("if".to_string()),
            ..valid_alias.entries()[0].clone()
        }]);
        assert!(
            language.validate_resolved_imports(&reserved_alias).is_err(),
            ".{} accepted a reserved resolved alias",
            descriptor.extension
        );

        let side_effect = ImportGroup::from(vec![ImportEntry {
            module: "example.module".to_string(),
            name: String::new(),
            alias: None,
            is_type_only: false,
            is_side_effect: true,
            is_wildcard: false,
        }]);
        assert_eq!(
            language.validate_resolved_imports(&side_effect).is_err(),
            SIDE_EFFECT_UNSUPPORTED.contains(&descriptor.id),
            ".{} side-effect import validation disagrees with its import form",
            descriptor.extension
        );

        let wildcard = ImportGroup::from(vec![ImportEntry {
            is_side_effect: false,
            is_wildcard: true,
            ..side_effect.entries()[0].clone()
        }]);
        assert_eq!(
            language.validate_resolved_imports(&wildcard).is_err(),
            WILDCARD_UNSUPPORTED.contains(&descriptor.id),
            ".{} wildcard import validation disagrees with its import form",
            descriptor.extension
        );
    }
}

#[test]
fn direct_and_layout_adapters_preserve_all_language_indentation() {
    let direct = CodeBlock::of("call(alpha, beta)\n%>body%<", ()).unwrap();
    let layout = CodeBlock::of("call(%>alpha,%Wbeta%<)\n%>body%<", ()).unwrap();

    for lang in languages() {
        let wide_direct = direct.render_standalone(lang.as_ref(), 120).unwrap();
        let wide_layout = layout.render_standalone(lang.as_ref(), 120).unwrap();
        assert_eq!(
            wide_layout,
            wide_direct,
            "wide adapter parity failed for .{}",
            lang.file_extension()
        );

        let narrow = layout.render_standalone(lang.as_ref(), 8).unwrap();
        let indent = lang.indent_unit();
        assert!(
            narrow.contains(&format!("\n{indent}beta)")),
            "wrapped argument lost indentation for .{}:\n{narrow}",
            lang.file_extension()
        );
        assert!(
            narrow.contains(&format!("\n{indent}body")),
            "body lost indentation for .{}:\n{narrow}",
            lang.file_extension()
        );
    }
}

#[test]
fn function_parameter_builder_indents_wrapped_continuations() {
    let function = FunSpec::builder("processRequest")
        .add_param(ParameterSpec::of(
            "configuration",
            TypeName::primitive("Configuration"),
        ))
        .add_param(ParameterSpec::of(
            "requestContext",
            TypeName::primitive("RequestContext"),
        ))
        .body(CodeBlock::of("return", ()).unwrap())
        .build()
        .unwrap();
    let output = FileSpec::builder_with(
        "function.ts",
        sigil_stitch::lang::typescript::TypeScript::new(),
    )
    .add_function(function)
    .build()
    .unwrap()
    .render(32)
    .unwrap();

    assert!(output.contains("\n  requestContext: RequestContext"));
    assert!(!output.contains("\nrequestContext"));
}

#[test]
fn primary_constructor_builder_indents_wrapped_continuations() {
    let type_spec = TypeSpec::builder("RequestConfiguration", TypeKind::Class)
        .add_primary_constructor_param(
            ParameterSpec::builder("endpointAddress", TypeName::primitive("String"))
                .is_property()
                .build()
                .unwrap(),
        )
        .add_primary_constructor_param(
            ParameterSpec::builder("requestTimeout", TypeName::primitive("Duration"))
                .is_property()
                .build()
                .unwrap(),
        )
        .build()
        .unwrap();
    let output = FileSpec::builder_with(
        "RequestConfiguration.kt",
        sigil_stitch::lang::kotlin::Kotlin::new(),
    )
    .add_type(type_spec)
    .build()
    .unwrap()
    .render(36)
    .unwrap();

    assert!(
        output.contains("\n    val requestTimeout: Duration"),
        "{output}"
    );
    assert!(!output.contains("\nval requestTimeout"));
}

#[test]
fn language_rewrites_run_before_the_layout_adapter() {
    let mut cpp = CodeBlock::builder();
    cpp.begin_control_flow("auto fn = [&](int x)", ());
    cpp.add_statement("return x * 2", ());
    cpp.end_control_flow();
    cpp.add("%Wnext", ());
    let cpp = cpp.build().unwrap();
    let cpp_output = cpp
        .render_standalone(&sigil_stitch::lang::cpp::Cpp::new(), 120)
        .unwrap();
    assert!(cpp_output.contains("};"), "{cpp_output}");
    assert!(cpp_output.ends_with(" next"), "{cpp_output}");

    let go = CodeBlock::of("value := <- channel%Wnext", ()).unwrap();
    let go_output = go
        .render_standalone(&sigil_stitch::lang::go::Go::new(), 120)
        .unwrap();
    assert!(go_output.contains("value := <-channel next"), "{go_output}");

    let haskell = CodeBlock::of("apply $value%Wnext", ()).unwrap();
    let haskell_output = haskell
        .render_standalone(&sigil_stitch::lang::haskell::Haskell::new(), 120)
        .unwrap();
    assert!(
        haskell_output.contains("apply $ value next"),
        "{haskell_output}"
    );

    let lua = CodeBlock::of("object: method()%Wnext", ()).unwrap();
    let lua_output = lua
        .render_standalone(&sigil_stitch::lang::lua::Lua::new(), 120)
        .unwrap();
    assert!(lua_output.contains("object:method() next"), "{lua_output}");
}

fn if_else_intent_block(soft_break: bool) -> CodeBlock {
    let mut block = CodeBlock::builder();
    block.begin_control_flow_with_intent(BlockIntent::If, "if (x > 0)", ());
    if soft_break {
        block.add_statement("call(alpha,%Wbeta)", ());
    } else {
        block.add_statement("call(alpha, beta)", ());
    }
    block.next_control_flow_with_intent(BlockIntent::Else, "else", ());
    block.add_statement("fallback()", ());
    block.end_control_flow();
    block.build().unwrap()
}

#[test]
fn intent_block_transitions_match_across_direct_and_layout_adapters() {
    let direct = if_else_intent_block(false);
    let layout = if_else_intent_block(true);

    for lang in languages() {
        let wide_direct = direct.render_standalone(lang.as_ref(), 240).unwrap();
        let wide_layout = layout.render_standalone(lang.as_ref(), 240).unwrap();
        assert_eq!(
            wide_layout,
            wide_direct,
            "wide adapter parity failed for .{}",
            lang.file_extension()
        );

        let narrow = layout.render_standalone(lang.as_ref(), 8).unwrap();
        let indent = lang.indent_unit();
        assert!(
            narrow.contains(&format!("\n{indent}beta)")),
            "wrapped intent block body lost indentation for .{}:\n{narrow}",
            lang.file_extension()
        );
    }
}

#[test]
fn block_intent_negative_near_matches_pass_on_the_layout_adapter() {
    let mut cpp = CodeBlock::builder();
    cpp.begin_control_flow("if (matrix[0] > 0)", ());
    cpp.add_statement("return matrix[0]", ());
    cpp.end_control_flow();
    cpp.add("%Wnext", ());
    let cpp = cpp.build().unwrap();
    let cpp_output = cpp
        .render_standalone(&sigil_stitch::lang::cpp::Cpp::new(), 120)
        .unwrap();
    assert!(!cpp_output.contains("};"), "{cpp_output}");
    assert!(cpp_output.ends_with(" next"), "{cpp_output}");

    let mut go = CodeBlock::builder();
    go.begin_control_flow("if fn.String() != \"func\"", ());
    go.end_control_flow();
    go.add_statement("(\"ordinary\")", ());
    go.add("%Wnext", ());
    let go = go.build().unwrap();
    let go_output = go
        .render_standalone(&sigil_stitch::lang::go::Go::new(), 120)
        .unwrap();
    assert!(go_output.contains("}\n(\"ordinary\")"), "{go_output}");
    assert!(!go_output.contains("}(\"ordinary\")"), "{go_output}");
}

#[test]
fn string_literal_escaping_matches_across_direct_and_layout_adapters() {
    let payload = "a\\b\"'c\nd\te\rf\\\x007\x00a\x00A$a${a}#{a}#$a";
    let direct = CodeBlock::of(
        "value = %S",
        (sigil_stitch::code_block::StringLitArg(payload.into()),),
    )
    .unwrap();
    let layout = CodeBlock::of(
        "value =%W%S",
        (sigil_stitch::code_block::StringLitArg(payload.into()),),
    )
    .unwrap();

    for descriptor in languages_registry::BUILT_IN_LANGUAGES {
        let lang = descriptor.adapter();
        let direct_out = direct.render_standalone(lang.as_ref(), 200).unwrap();
        let wide_layout = layout.render_standalone(lang.as_ref(), 200).unwrap();
        assert_eq!(
            wide_layout, direct_out,
            "wide string literal adapter parity failed for .{}",
            descriptor.extension
        );
        let narrow_layout = layout.render_standalone(lang.as_ref(), 12).unwrap();
        let expected_literal = lang.render_string_literal(payload);
        assert_eq!(
            narrow_layout,
            format!("value =\n{expected_literal}"),
            "wrapped string literal adapter parity failed for .{}",
            descriptor.extension
        );
        if !matches!(descriptor.id, "bash" | "zsh") {
            assert!(
                !direct_out.contains(['\r', '\n', '\t', '\0']),
                "raw control character leaked for .{}: {direct_out:?}",
                descriptor.extension
            );
        }
    }
}

#[test]
fn every_builtin_preserves_layout_indentation_parity_across_direct_and_layout() {
    for descriptor in languages_registry::BUILT_IN_LANGUAGES {
        for (label, language) in [
            ("default", descriptor.adapter()),
            ("custom", descriptor.adapter_with_indent("--->")),
        ] {
            let indent = language.indent_unit();

            let plain_layout = CodeBlock::__sigil_layout(
                CodeBlock::of("alpha\nbeta", ()).unwrap(),
                true,
                false,
                "(",
                ")",
                "(",
                ")",
            );
            let direct = CodeBlock::of("%>%L%<", (plain_layout.clone(),))
                .unwrap()
                .render_standalone(language.as_ref(), 120)
                .unwrap();
            let layout = CodeBlock::of("%>%L%Wtail%<", (plain_layout,))
                .unwrap()
                .render_standalone(language.as_ref(), 120)
                .unwrap();
            assert_eq!(
                direct,
                format!("{indent}(alpha\n{indent}beta)"),
                "direct layout parity failed for {} ({label})",
                descriptor.id
            );
            assert_eq!(
                layout,
                format!("{direct} tail"),
                "layout-adapter parity failed for {} ({label})",
                descriptor.id
            );

            let edged = CodeBlock::__sigil_layout_with_edges(
                CodeBlock::of("alpha,%Wbeta", ()).unwrap(),
                true,
                false,
                true,
                true,
                "(",
                ")",
                "(",
                ")",
            );
            let indented_edged = CodeBlock::of("%>%L%<", (edged,)).unwrap();
            assert_eq!(
                indented_edged
                    .render_standalone(language.as_ref(), 120)
                    .unwrap(),
                format!("{indent}(alpha, beta)"),
                "flat indented edged layout failed for {} ({label})",
                descriptor.id
            );
            assert_eq!(
                indented_edged
                    .render_standalone(language.as_ref(), 10)
                    .unwrap(),
                format!("{indent}(\n{indent}{indent}alpha,\n{indent}{indent}beta,\n{indent})"),
                "broken indented edged layout failed for {} ({label})",
                descriptor.id
            );

            let alt_delims = CodeBlock::__sigil_layout(
                CodeBlock::of("very_long_expression", ()).unwrap(),
                true,
                false,
                "",
                "",
                "(",
                ")",
            );
            let indented_alt = CodeBlock::of("%>%L%<", (alt_delims.clone(),)).unwrap();
            assert_eq!(
                indented_alt
                    .render_standalone(language.as_ref(), 120)
                    .unwrap(),
                format!("{indent}very_long_expression"),
                "flat alt-delimiter layout failed for {} ({label})",
                descriptor.id
            );
            assert_eq!(
                indented_alt
                    .render_standalone(language.as_ref(), 8)
                    .unwrap(),
                format!("{indent}(very_long_expression)"),
                "broken alt-delimiter layout failed for {} ({label})",
                descriptor.id
            );
            let with_sibling = CodeBlock::of("%>%L%Wtail%<", (alt_delims,)).unwrap();
            assert_eq!(
                with_sibling
                    .render_standalone(language.as_ref(), 120)
                    .unwrap(),
                format!("{indent}very_long_expression tail"),
                "sibling-layout alt-delimiter layout failed for {} ({label})",
                descriptor.id
            );
        }
    }
}

#[test]
fn checked_rewrite_errors_match_across_direct_and_layout_paths_and_leave_renderer_reusable() {
    #[derive(Debug)]
    struct CheckedParityLang {
        try_rewrite_calls: Rc<std::cell::Cell<usize>>,
        downstream_events: Rc<RefCell<Vec<&'static str>>>,
    }

    impl RendererLang for CheckedParityLang {
        fn file_extension(&self) -> &str {
            "parity"
        }

        fn line_comment_prefix(&self) -> &str {
            "//"
        }

        fn indent_unit(&self) -> &str {
            "  "
        }

        fn try_rewrite_nodes(&self, nodes: &mut Vec<CodeNode>) -> Result<(), SigilStitchError> {
            self.try_rewrite_calls.set(self.try_rewrite_calls.get() + 1);
            sigil_stitch::lang::rewrite::try_walk_nodes_mut(nodes, |slice| {
                if slice
                    .iter()
                    .any(|node| matches!(node, CodeNode::Literal(text) if text.contains("FAIL")))
                {
                    slice.push(CodeNode::Dedent);
                    return Err(SourcePreparationError::RewriteRejected {
                        language: self.file_extension().to_owned(),
                        reason: "intentional checked rewrite error".to_string(),
                    }
                    .into());
                }
                Ok(())
            })
        }

        fn lower_float_value(
            &self,
            _value: &sigil_stitch::float_value::FloatValue,
        ) -> Result<CodeBlock, SigilStitchError> {
            self.downstream_events.borrow_mut().push("lower_float");
            CodeBlock::of("0.0", ())
        }

        fn lower_type_name(&self, type_name: &TypeName) -> Result<CodeBlock, SigilStitchError> {
            self.downstream_events.borrow_mut().push("lower_type");
            CodeBlock::of("%T", (type_name.clone(),))
        }

        fn render_statement_end(&self) -> Result<&str, SigilStitchError> {
            self.downstream_events.borrow_mut().push("statement");
            Ok(";")
        }

        fn render_block_open(
            &self,
            _intent: BlockIntent,
            _condition: &str,
        ) -> Result<&str, SigilStitchError> {
            self.downstream_events.borrow_mut().push("open");
            Ok(" {")
        }

        fn render_block_close(
            &self,
            _intent: BlockIntent,
            _condition: &str,
        ) -> Result<&str, SigilStitchError> {
            self.downstream_events.borrow_mut().push("close");
            Ok("}")
        }

        fn render_branch_transition(
            &self,
            _intent: BlockIntent,
            _condition: &str,
        ) -> Result<String, SigilStitchError> {
            self.downstream_events.borrow_mut().push("transition");
            Ok("} ".to_string())
        }
    }

    let make_case = |position: &str, layout: bool| -> CodeBlock {
        let mut leaf = if layout {
            CodeBlock::of("FAIL%Wtail", ()).unwrap()
        } else {
            CodeBlock::of("FAIL tail", ()).unwrap()
        };
        let mut builder = CodeBlock::builder();
        builder.add_statement(
            "%T %L",
            (
                TypeName::primitive("Unreached"),
                sigil_stitch::float_value::FloatValue::Binary32(0),
            ),
        );
        let mut block = builder.build().unwrap();
        match position {
            "root" => {
                let leaf_nodes = std::mem::take(leaf.nodes_mut());
                block.nodes_mut().splice(0..0, leaf_nodes);
                assert!(
                    block.nodes_mut().iter().any(
                        |node| matches!(node, CodeNode::Literal(text) if text.contains("FAIL"))
                    )
                );
            }
            "nested" => {
                block.nodes_mut().insert(0, CodeNode::Nested(leaf));
                assert!(matches!(
                    block.nodes_mut().first(),
                    Some(CodeNode::Nested(_))
                ));
            }
            "sequence" => {
                let leaf_nodes = std::mem::take(leaf.nodes_mut());
                block.nodes_mut().insert(0, CodeNode::Sequence(leaf_nodes));
                assert!(matches!(
                    block.nodes_mut().first(),
                    Some(CodeNode::Sequence(_))
                ));
            }
            "layout" => {
                let mut layout = CodeBlock::__sigil_layout(leaf, true, false, "(", ")", "(", ")");
                let layout_nodes = std::mem::take(layout.nodes_mut());
                block.nodes_mut().splice(0..0, layout_nodes);
                assert!(matches!(
                    block.nodes_mut().first(),
                    Some(CodeNode::Layout(_))
                ));
            }
            _ => unreachable!(),
        }
        block
    };

    let try_rewrite_calls = Rc::new(std::cell::Cell::new(0));
    let downstream_events = Rc::new(RefCell::new(Vec::new()));
    let lang = CheckedParityLang {
        try_rewrite_calls: try_rewrite_calls.clone(),
        downstream_events: downstream_events.clone(),
    };
    let imports = ImportGroup::new();
    let renderer = sigil_stitch::code_renderer::CodeRenderer::new(&lang, &imports, 8);

    for position in ["root", "nested", "sequence", "layout"] {
        for layout in [false, true] {
            try_rewrite_calls.set(0);
            downstream_events.borrow_mut().clear();

            let failing = make_case(position, layout);
            let before_json = serde_json::to_value(&failing).unwrap();

            let err = renderer.render(&failing).unwrap_err();
            assert!(
                matches!(
                    err.source_preparation(),
                    Some(SourcePreparationError::RewriteRejected { language, reason })
                        if language == "parity"
                            && reason == "intentional checked rewrite error"
                ),
                "position={position}, layout={layout}: unexpected error {err:?}"
            );
            assert_eq!(try_rewrite_calls.get(), 1);
            assert!(
                downstream_events.borrow().is_empty(),
                "position={position}, layout={layout}: unexpected downstream events {:?}",
                downstream_events.borrow()
            );
            assert_eq!(
                serde_json::to_value(&failing).unwrap(),
                before_json,
                "position={position}, layout={layout}: original CodeBlock was mutated"
            );

            // Same CodeRenderer instance stays clean and reusable for both direct and layout blocks.
            let direct_ok = CodeBlock::of("ok direct", ()).unwrap();
            assert_eq!(renderer.render(&direct_ok).unwrap(), "ok direct");
            let layout_ok = CodeBlock::of("list(%>%Walpha,%Wbeta%<)", ()).unwrap();
            assert_eq!(
                renderer.render(&layout_ok).unwrap(),
                "list(\n  alpha,\n  beta)"
            );
        }
    }
}
