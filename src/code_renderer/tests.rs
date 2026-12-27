use super::*;
use super::{direct::DirectAdapter, pretty::PrettyAdapter};

use crate::code_block::{CodeBlock, CommentArg, StringLitArg, VerbatimStrArg};
use crate::code_node::{BlockIntent, LayoutBlock, LayoutBreakMode, LayoutGroupMode};
use crate::error::{SourcePreparationError, StructureViolation};
use crate::float_value::FloatValue;
use crate::import::ImportGroup;
use crate::lang::typescript::TypeScript;
use crate::lang::{CommentLayout, RendererLang};
use crate::spec::file_spec::FileSpec;
use crate::spec::where_spec::{CallableParam, CallableParamPresence, TypeArgument};
use crate::type_name::TypeName;

#[derive(Debug)]
struct TestLang {
    indent: &'static str,
    multiline_strings: bool,
    reject_bad_after_rewrite: bool,
    opaque_comments: bool,
}

impl RendererLang for TestLang {
    fn file_extension(&self) -> &str {
        "test"
    }

    fn line_comment_prefix(&self) -> &str {
        "//"
    }

    fn indent_unit(&self) -> &str {
        self.indent
    }

    fn comment_layout(&self, _text: &str) -> CommentLayout {
        if self.opaque_comments {
            CommentLayout::WidthOpaque
        } else {
            CommentLayout::WidthAware
        }
    }
    fn render_string_literal(&self, value: &str) -> String {
        if self.multiline_strings {
            value.to_string()
        } else {
            format!("\"{value}\"")
        }
    }

    fn render_verbatim_string(&self, value: &str) -> String {
        self.render_string_literal(value)
    }

    fn try_rewrite_nodes(&self, nodes: &mut Vec<CodeNode>) -> Result<(), SigilStitchError> {
        if self.reject_bad_after_rewrite
            && matches!(nodes.first(), Some(CodeNode::Literal(text)) if text == "bad")
        {
            nodes.push(CodeNode::Dedent);
        }
        Ok(())
    }
}

fn test_lang(indent: &'static str) -> TestLang {
    TestLang {
        indent,
        multiline_strings: false,
        reject_bad_after_rewrite: false,
        opaque_comments: false,
    }
}
fn render_block(block: &CodeBlock, width: usize) -> String {
    let ts = TypeScript::new();
    let imports = ImportGroup::new();
    let renderer = CodeRenderer::new(&ts, &imports, width);
    renderer.render(block).unwrap()
}
#[test]
fn comment_width_policy_is_owned_by_the_selected_adapter() {
    let payload = || CommentArg("note\n\na very long comment".to_string());
    let block = CodeBlock::of("%R%Wtail", (payload(),)).unwrap();
    let lang = TestLang {
        opaque_comments: true,
        ..test_lang("  ")
    };
    let imports = ImportGroup::new();
    let renderer = CodeRenderer::new(&lang, &imports, 8);
    let direct_block = CodeBlock::of("%R", (payload(),)).unwrap();
    assert_eq!(
        renderer.render(&direct_block).unwrap(),
        "// note\n//\n// a very long comment"
    );
    assert_eq!(
        renderer.render(&block).unwrap(),
        "// note\n//\n// a very long comment tail"
    );
    let width_aware = test_lang("  ");
    assert_eq!(
        CodeRenderer::new(&width_aware, &imports, 8)
            .render(&block)
            .unwrap(),
        "// note\n//\n// a very long comment\ntail"
    );
}

#[test]
fn layout_capsule_chooses_flat_and_broken_delimiter_alternatives() {
    let layout = LayoutBlock::consistent(
        LayoutBreakMode::Space,
        "",
        "",
        "(",
        ")",
        vec![
            CodeNode::Literal("VeryLongFirst".to_string()),
            CodeNode::Indent,
            CodeNode::SoftBreak,
            CodeNode::Literal("| VeryLongSecond".to_string()),
            CodeNode::Dedent,
        ],
    );
    let block = CodeBlock {
        nodes: vec![CodeNode::Layout(layout)],
    };

    assert_eq!(render_block(&block, 80), "VeryLongFirst | VeryLongSecond");
    assert_eq!(
        render_block(&block, 12),
        "(VeryLongFirst\n  | VeryLongSecond)"
    );
}

#[test]
fn layout_edges_keep_commas_off_empty_and_flat_groups() {
    let wrap = |body| {
        CodeBlock::__sigil_layout_with_edges(
            body, true, false, true, true, "call(", ")", "call(", ")",
        )
    };
    let empty = wrap(CodeBlock::of("", ()).unwrap());
    assert_eq!(render_block(&empty, 4), "call()");

    let call = wrap(CodeBlock::of("first_item,%Wsecond_item", ()).unwrap());
    assert_eq!(render_block(&call, 80), "call(first_item, second_item)");
    assert_eq!(
        render_block(&call, 18),
        "call(\n  first_item,\n  second_item,\n)"
    );
}

#[test]
fn preferred_layout_preserves_hard_lines_and_tab_indentation() {
    let body = CodeBlock::of("first_value\n\nsecond_value", ()).unwrap();
    let layout = LayoutBlock::consistent(LayoutBreakMode::Space, "", "", "(", ")", body.nodes)
        .with_preferred_inner_breaks();
    let block = CodeBlock::of(
        "const long_name = %L",
        CodeBlock {
            nodes: vec![CodeNode::Layout(layout)],
        },
    )
    .unwrap();
    let lang = test_lang("\t");
    let imports = ImportGroup::new();
    assert_eq!(
        CodeRenderer::new(&lang, &imports, 24)
            .render(&block)
            .unwrap(),
        "const long_name = (\n\tfirst_value\n\n\tsecond_value\n)"
    );
}

#[test]
fn layout_capsule_survives_file_preparation_pipeline() {
    let layout = LayoutBlock::consistent(
        LayoutBreakMode::Space,
        "call(",
        ")",
        "call(",
        ")",
        vec![
            CodeNode::Literal("first".to_string()),
            CodeNode::Indent,
            CodeNode::SoftBreak,
            CodeNode::Literal("second".to_string()),
            CodeNode::Dedent,
        ],
    );
    let body = CodeBlock {
        nodes: vec![CodeNode::Layout(layout)],
    };
    let file = FileSpec::builder("layout.ts")
        .add_code(body)
        .build()
        .unwrap();
    assert_eq!(file.render(80).unwrap(), "call(first second)\n");
    let float_layout = LayoutBlock::consistent(
        LayoutBreakMode::Space,
        "",
        "",
        "",
        "",
        vec![CodeNode::FloatValue(FloatValue::Binary32(0x3f80_0000))],
    );
    let float_file = FileSpec::builder("float.rs")
        .add_code(CodeBlock {
            nodes: vec![CodeNode::Layout(float_layout)],
        })
        .build()
        .unwrap();
    assert!(!float_file.render(80).unwrap().is_empty());
}

#[test]
fn layout_capsule_supports_flat_empty_breaks_and_explicit_continuation_scope() {
    let layout = LayoutBlock::consistent(
        LayoutBreakMode::Empty,
        "dict[",
        "]",
        "dict[",
        "]",
        vec![
            CodeNode::Literal("VeryLongKey".to_string()),
            CodeNode::Indent,
            CodeNode::SoftBreak,
            CodeNode::Literal("VeryLongValue".to_string()),
            CodeNode::Dedent,
        ],
    );
    let block = CodeBlock {
        nodes: vec![CodeNode::Layout(layout)],
    };

    assert_eq!(render_block(&block, 80), "dict[VeryLongKeyVeryLongValue]");
    assert_eq!(
        render_block(&block, 12),
        "dict[VeryLongKey\n  VeryLongValue]"
    );
}

#[test]
fn test_simple_statement() {
    let mut builder = CodeBlock::builder();
    builder.add_statement("const x = 42", ());
    let output = render_block(&builder.build().unwrap(), 80);
    assert_eq!(output.trim(), "const x = 42;");
}

#[test]
fn test_control_flow() {
    let mut builder = CodeBlock::builder();
    builder.begin_control_flow("if (x > 0)", ());
    builder.add_statement("return x", ());
    builder.end_control_flow();
    let output = render_block(&builder.build().unwrap(), 80);
    assert!(output.contains("if (x > 0) {"));
    assert!(output.contains("  return x;"));
    assert!(output.contains('}'));
}

#[test]
fn test_if_else() {
    let mut builder = CodeBlock::builder();
    builder.begin_control_flow("if (x > 0)", ());
    builder.add_statement("return x", ());
    builder.next_control_flow("else", ());
    builder.add_statement("return 0", ());
    builder.end_control_flow();
    let output = render_block(&builder.build().unwrap(), 80);
    assert!(output.contains("} else {"));
    assert!(output.contains("  return 0;"));
}

#[test]
fn block_intents_render_through_external_hooks_and_keyword_delimiters() {
    #[derive(Debug)]
    struct BlockLang;

    impl RendererLang for BlockLang {
        fn file_extension(&self) -> &str {
            "block"
        }

        fn line_comment_prefix(&self) -> &str {
            "//"
        }

        fn indent_unit(&self) -> &str {
            "  "
        }

        fn render_statement_end(&self) -> Result<&str, SigilStitchError> {
            Ok(";")
        }

        fn render_block_open(
            &self,
            intent: BlockIntent,
            condition: &str,
        ) -> Result<&str, SigilStitchError> {
            Ok(match (intent, condition) {
                (BlockIntent::If, "if ready") => " <if-open>",
                (BlockIntent::Else, "else") => " <else-open>",
                other => panic!("unexpected block: {other:?}"),
            })
        }

        fn render_block_close(
            &self,
            intent: BlockIntent,
            condition: &str,
        ) -> Result<&str, SigilStitchError> {
            assert_eq!((intent, condition), (BlockIntent::If, "if ready"));
            Ok("<close>")
        }

        fn render_branch_transition(
            &self,
            intent: BlockIntent,
            condition: &str,
        ) -> Result<String, SigilStitchError> {
            assert_eq!((intent, condition), (BlockIntent::If, "if ready"));
            Ok("<branch> ".into())
        }
    }

    let mut builder = CodeBlock::builder();
    builder.begin_control_flow("if ready", ());
    builder.add_statement("first", ());
    builder.next_control_flow("else", ());
    builder.add_statement("second", ());
    builder.end_control_flow();
    let block = builder.build().unwrap();
    let imports = ImportGroup::new();

    assert_eq!(
        CodeRenderer::new(&BlockLang, &imports, 80)
            .render(&block)
            .unwrap(),
        "if ready <if-open>\n  first;\n<branch> else <else-open>\n  second;\n<close>\n"
    );
    assert_eq!(
        CodeRenderer::new(&crate::lang::bash::Bash::new(), &imports, 80)
            .render(&block)
            .unwrap(),
        "if ready; then\n    first\nelse\n    second\nfi\n"
    );
}

#[test]
fn test_type_rendering() {
    let user = TypeName::importable("./models", "User");
    let imports = ImportGroup::from(vec![crate::import::ImportEntry {
        module: "./models".to_string(),
        name: "User".to_string(),
        alias: None,
        is_type_only: true,
        is_side_effect: false,
        is_wildcard: false,
    }]);
    let block = CodeBlock::of("const u: %T = getUser()", (user,)).unwrap();
    let ts = TypeScript::new();
    let renderer = CodeRenderer::new(&ts, &imports, 80);
    assert_eq!(
        renderer.render(&block).unwrap(),
        "const u: User = getUser()"
    );
}

#[test]
fn test_string_literal() {
    let block = CodeBlock::of(
        "const x = %S",
        (crate::code_block::StringLitArg("hello".to_string()),),
    )
    .unwrap();
    assert_eq!(render_block(&block, 80), "const x = 'hello'");
}

#[test]
fn default_type_lowerer_rejects_string_singletons() {
    let block = CodeBlock::of("%T", (TypeName::string_literal("active"),)).unwrap();
    let lang = test_lang("  ");
    let imports = ImportGroup::new();
    let renderer = CodeRenderer::new(&lang, &imports, 80);

    assert!(matches!(
        renderer.render(&block).unwrap_err().source_preparation(),
        Some(SourcePreparationError::UnsupportedTypeName { language, .. })
            if language == "test"
    ));
}

#[test]
fn test_nested_indent() {
    let mut builder = CodeBlock::builder();
    builder.begin_control_flow("if (a)", ());
    builder.begin_control_flow("if (b)", ());
    builder.add_statement("return c", ());
    builder.end_control_flow();
    builder.end_control_flow();
    let output = render_block(&builder.build().unwrap(), 80);
    assert!(output.contains("    return c;"));
}

#[test]
fn test_comment() {
    let mut builder = CodeBlock::builder();
    builder.add_comment("This is a comment");
    let output = render_block(&builder.build().unwrap(), 80);
    assert!(output.contains("// This is a comment"));
}

#[test]
fn empty_comment_uses_the_language_delimiters_without_padding() {
    let mut builder = CodeBlock::builder();
    builder.add_comment("");
    assert_eq!(render_block(&builder.build().unwrap(), 80), "//\n");
}

#[test]
fn test_multiline_literal_via_percent_l_reindents_each_line() {
    let mut builder = CodeBlock::builder();
    builder.begin_control_flow("interface User", ());
    builder.add("%L", "/**\n * The user's name.\n */".to_string());
    builder.add_line();
    builder.end_control_flow();
    let output = render_block(&builder.build().unwrap(), 80);
    assert!(output.contains("  /**"));
    assert!(output.contains("   * The user's name."));
    assert!(output.contains("   */"));
    assert!(!output.contains("\n * The user's name."));
    assert!(!output.contains("\n */"));
}

#[test]
fn test_multiline_literal_direct_reindents_each_line() {
    let mut builder = CodeBlock::builder();
    builder.begin_control_flow("function f()", ());
    builder.add("line1\nline2\nline3", ());
    builder.add_line();
    builder.end_control_flow();
    let output = render_block(&builder.build().unwrap(), 80);
    assert!(output.contains("  line1"));
    assert!(output.contains("  line2"));
    assert!(output.contains("  line3"));
    assert!(!output.contains("\nline2"));
}

#[test]
fn haskell_class_opens_with_where() {
    use crate::lang::haskell::Haskell;

    let haskell = Haskell::new();
    let imports = ImportGroup::new();
    let mut builder = CodeBlock::builder();
    builder.begin_control_flow("class Functor f", ());
    builder.add_statement("fmap :: a -> b", ());
    builder.end_control_flow();
    let block = builder.build().unwrap();
    let renderer = CodeRenderer::new(&haskell, &imports, 80);
    let output = renderer.render(&block).unwrap();
    assert!(output.contains("class Functor f where"));
}

#[test]
fn pretty_path_preserves_exact_tab_indentation() {
    let block = CodeBlock::of("list(%>%Walpha,%Wbeta%<%W)", ()).unwrap();
    let lang = test_lang("\t");
    let imports = ImportGroup::new();
    let renderer = CodeRenderer::new(&lang, &imports, 8);

    let output = renderer.render(&block).unwrap();
    assert_eq!(output, "list(\n\talpha,\n\tbeta )");
    assert!(!output.contains("\n "));
}

#[test]
fn pretty_path_preserves_exact_multi_character_indentation() {
    let block = CodeBlock::of("list(%>%Walpha,%Wbeta%<%W)", ()).unwrap();
    let lang = test_lang(".-");
    let imports = ImportGroup::new();
    let renderer = CodeRenderer::new(&lang, &imports, 8);

    let output = renderer.render(&block).unwrap();
    assert_eq!(output, "list(\n.-alpha,\n.-beta )");
    assert!(!output.contains("\n  "));
}

#[test]
fn pretty_path_reindents_multiline_structured_text() {
    let mut builder = CodeBlock::builder();
    builder.add("x(%>%W", ());
    builder.add_comment("first\nsecond");
    builder.add("%<)", ());

    let output = render_block(&builder.build().unwrap(), 8);
    assert_eq!(output, "x(\n  // first\n  // second\n)");
    assert!(!output.contains("\n//"));
}

#[test]
fn opaque_multiline_hook_output_is_not_reindented() {
    let lang = TestLang {
        indent: "  ",
        multiline_strings: true,
        reject_bad_after_rewrite: false,
        opaque_comments: false,
    };
    let imports = ImportGroup::new();

    let direct = CodeBlock::of(
        "%>value: %S%<",
        (StringLitArg("first\nsecond".to_string()),),
    )
    .unwrap();
    let renderer = CodeRenderer::new(&lang, &imports, 80);
    assert_eq!(renderer.render(&direct).unwrap(), "  value: first\nsecond");

    let pretty =
        CodeBlock::of("x(%>%W%S%<)", (StringLitArg("first\nsecond".to_string()),)).unwrap();
    assert_eq!(renderer.render(&pretty).unwrap(), "x( first\nsecond)");

    let direct = CodeBlock::of(
        "%>value: %V%<",
        (VerbatimStrArg("first\nsecond".to_string()),),
    )
    .unwrap();
    assert_eq!(renderer.render(&direct).unwrap(), "  value: first\nsecond");

    let pretty = CodeBlock::of(
        "x(%>%W%V%<)",
        (VerbatimStrArg("first\nsecond".to_string()),),
    )
    .unwrap();
    assert_eq!(renderer.render(&pretty).unwrap(), "x( first\nsecond)");

    let whitespace_lines = "first\n   \n\t\nsecond";
    let pretty = CodeBlock::of("%S%Wtail", (StringLitArg(whitespace_lines.to_string()),)).unwrap();
    assert_eq!(
        renderer.render(&pretty).unwrap(),
        "first\n   \n\t\nsecond tail"
    );

    let pretty =
        CodeBlock::of("%V%Wtail", (VerbatimStrArg(whitespace_lines.to_string()),)).unwrap();
    assert_eq!(
        renderer.render(&pretty).unwrap(),
        "first\n   \n\t\nsecond tail"
    );
}

#[test]
fn soft_break_uses_display_width_at_zero_and_unicode_boundaries() {
    let combining = CodeBlock::of("é%Wz", ()).unwrap();
    assert_eq!(render_block(&combining, 3), "é z");
    assert_eq!(render_block(&combining, 2), "é\nz");
    assert_eq!(render_block(&combining, 0), "é\nz");

    let cjk = CodeBlock::of("界%Wz", ()).unwrap();
    assert_eq!(render_block(&cjk, 4), "界 z");
    assert_eq!(render_block(&cjk, 3), "界\nz");

    let control = CodeBlock::of("\u{7}a%Wz", ()).unwrap();
    assert_eq!(render_block(&control, 4), "\u{7}a z");
    assert_eq!(render_block(&control, 3), "\u{7}a\nz");
}

#[test]
fn broken_soft_break_does_not_indent_an_empty_line() {
    let block = CodeBlock::of("x(%>%W\nvalue%<)", ()).unwrap();

    let output = render_block(&block, 2);
    assert_eq!(output, "x(\n\n  value)");
    assert!(
        !output
            .lines()
            .any(|line| !line.is_empty() && line.trim().is_empty())
    );
}

#[test]
fn nested_and_sequence_soft_breaks_select_the_pretty_adapter() {
    let nested = CodeBlock::of("nested(%>%Wa,%Wb%<)", ()).unwrap();
    let mut block = CodeBlock::of("outer[%L]", nested).unwrap();
    block.nodes.push(CodeNode::Sequence(vec![
        CodeNode::Literal(" tail(".to_string()),
        CodeNode::Indent,
        CodeNode::SoftBreak,
        CodeNode::Literal("c".to_string()),
        CodeNode::Dedent,
        CodeNode::Literal(")".to_string()),
    ]));

    let output = render_block(&block, 8);
    assert!(output.contains("nested(\n  a,\n  b)"));
    assert!(output.contains("tail(\n  c)"));
}

#[test]
fn sequence_soft_break_alone_selects_the_pretty_adapter() {
    let mut block = CodeBlock::of("outer", ()).unwrap();
    block.nodes.push(CodeNode::Sequence(vec![
        CodeNode::SoftBreak,
        CodeNode::Literal("child".to_string()),
    ]));

    assert_eq!(render_block(&block, 6), "outer\nchild");
}

#[test]
fn prepared_renderer_rejects_non_terminal_types_and_deferred_floating_values() {
    let rust = crate::lang::rust::Rust::new();
    let imports = ImportGroup::new();
    let renderer = CodeRenderer::new(&rust, &imports, 80);
    // Bypass preparation deliberately to check the terminal renderer's invariant.
    for (prefix, path) in [("", RenderPath::Direct), ("%W", RenderPath::Pretty)] {
        let value = FloatValue::Binary32(0);
        let deferred = CodeBlock::of(&format!("{prefix}%L"), value).unwrap();
        assert_eq!(
            renderer.render_prepared(&deferred),
            Err(RenderError::UnexpectedFloatValue {
                path,
                language: "rs".to_owned(),
                value
            }
            .into())
        );
        let deferred_type = CodeBlock::of(
            &format!("{prefix}%T"),
            (TypeName::array(TypeName::primitive("u32")),),
        )
        .unwrap();
        assert_eq!(
            renderer.render_prepared(&deferred_type),
            Err(RenderError::UnexpectedTypeReference { path }.into())
        );
    }
    assert_eq!(
        renderer
            .render_prepared(&CodeBlock::of("ready", ()).unwrap())
            .unwrap(),
        "ready"
    );
}

#[test]
fn direct_adapter_reports_invalid_internal_operations() {
    let mut adapter = DirectAdapter::new("  ", 80);
    assert_eq!(
        adapter.dedent(),
        Err(RenderError::DedentUnderflow {
            path: RenderPath::Direct
        }
        .into())
    );
    assert_eq!(
        adapter.end_group(),
        Err(RenderError::UnmatchedGroupEnd {
            path: RenderPath::Direct
        }
        .into())
    );

    let layout = LayoutBlock::consistent(LayoutBreakMode::Space, "", "", "", "", Vec::new());
    assert_eq!(
        adapter.end_layout(&layout),
        Err(RenderError::UnmatchedLayoutEnd {
            path: RenderPath::Direct
        }
        .into())
    );

    let mut mismatched = DirectAdapter::new("  ", 80);
    mismatched
        .begin_group(LayoutGroup::IndependentBreaks)
        .unwrap();
    assert_eq!(
        mismatched.end_layout(&layout),
        Err(RenderError::UnmatchedLayoutEnd {
            path: RenderPath::Direct
        }
        .into())
    );
    assert_eq!(
        mismatched.finish(),
        Err(RenderError::UnclosedGroup {
            path: RenderPath::Direct
        }
        .into())
    );

    let mut mismatched_group = DirectAdapter::new("  ", 80);
    mismatched_group.begin_layout(&layout).unwrap();
    assert_eq!(
        mismatched_group.end_group(),
        Err(RenderError::UnmatchedGroupEnd {
            path: RenderPath::Direct
        }
        .into())
    );

    let mut underflow = DirectAdapter::new("  ", 80);
    underflow.begin_layout(&layout).unwrap();
    assert_eq!(
        underflow.dedent(),
        Err(RenderError::LayoutDedentUnderflow {
            path: RenderPath::Direct
        }
        .into())
    );

    let mut unbalanced = DirectAdapter::new("  ", 80);
    unbalanced.begin_layout(&layout).unwrap();
    unbalanced.indent().unwrap();
    assert_eq!(
        unbalanced.end_layout(&layout),
        Err(RenderError::UnbalancedLayoutIndent {
            path: RenderPath::Direct
        }
        .into())
    );

    let mut global_overflow = DirectAdapter::new("  ", 80);
    global_overflow.set_indent_depth_for_test(usize::MAX);
    assert_eq!(
        global_overflow.indent(),
        Err(RenderError::IndentOverflow {
            path: RenderPath::Direct
        }
        .into())
    );

    let mut layout_overflow = DirectAdapter::new("  ", 80);
    layout_overflow.begin_layout(&layout).unwrap();
    layout_overflow.set_layout_indent_for_test(usize::MAX);
    assert_eq!(
        layout_overflow.indent(),
        Err(RenderError::LayoutIndentOverflow {
            path: RenderPath::Direct
        }
        .into())
    );

    let empty_layout =
        LayoutBlock::consistent(LayoutBreakMode::Empty, "[", "]", "[", "]", Vec::new());
    let mut empty_adapter = DirectAdapter::new("  ", 80);
    empty_adapter.begin_layout(&empty_layout).unwrap();
    empty_adapter.soft_break().unwrap();
    empty_adapter.end_layout(&empty_layout).unwrap();
    assert_eq!(empty_adapter.finish().unwrap(), "[]");
    adapter.soft_break().unwrap();
    assert_eq!(adapter.finish().unwrap(), " ");
}

#[test]
fn pretty_adapter_reports_invalid_internal_operations() {
    let mut adapter = PrettyAdapter::new("  ", 80);
    assert_eq!(
        adapter.dedent(),
        Err(RenderError::DedentUnderflow {
            path: RenderPath::Pretty
        }
        .into())
    );
    assert_eq!(
        adapter.end_group(),
        Err(RenderError::UnmatchedGroupEnd {
            path: RenderPath::Pretty
        }
        .into())
    );
    let layout = LayoutBlock::consistent(LayoutBreakMode::Space, "", "", "", "", Vec::new());
    assert_eq!(
        adapter.end_layout(&layout),
        Err(RenderError::UnmatchedLayoutEnd {
            path: RenderPath::Pretty
        }
        .into())
    );
    let independent = LayoutBlock::new(
        LayoutGroupMode::Independent,
        LayoutBreakMode::Space,
        "",
        "",
        "",
        "",
        vec![CodeNode::SoftBreak],
    );
    let mut independent_adapter = PrettyAdapter::new("  ", 80);
    independent_adapter.begin_layout(&independent).unwrap();
    independent_adapter.soft_break().unwrap();
    independent_adapter.end_layout(&independent).unwrap();

    adapter.begin_group(LayoutGroup::IndependentBreaks).unwrap();
    assert_eq!(
        adapter.finish(),
        Err(RenderError::UnclosedGroup {
            path: RenderPath::Pretty
        }
        .into())
    );
}

#[test]
fn pretty_adapter_rejects_unbalanced_layout_scopes() {
    let layout = LayoutBlock::consistent(LayoutBreakMode::Space, "", "", "", "", Vec::new());

    let mut underflow = PrettyAdapter::new("  ", 80);
    underflow.begin_layout(&layout).unwrap();
    assert_eq!(
        underflow.dedent(),
        Err(RenderError::LayoutDedentUnderflow {
            path: RenderPath::Pretty
        }
        .into())
    );

    let mut unbalanced = PrettyAdapter::new("  ", 80);
    unbalanced.begin_layout(&layout).unwrap();
    unbalanced.indent().unwrap();
    let mut global_overflow = PrettyAdapter::new("  ", 80);
    global_overflow.set_indent_depth_for_test(usize::MAX);
    assert_eq!(
        global_overflow.indent(),
        Err(RenderError::IndentOverflow {
            path: RenderPath::Pretty
        }
        .into())
    );

    let mut layout_overflow = PrettyAdapter::new("  ", 80);
    layout_overflow.begin_layout(&layout).unwrap();
    layout_overflow.set_layout_indent_for_test(usize::MAX);
    assert_eq!(
        layout_overflow.indent(),
        Err(RenderError::LayoutIndentOverflow {
            path: RenderPath::Pretty
        }
        .into())
    );

    let mut continuation_overflow = PrettyAdapter::new("  ", 80);
    continuation_overflow.set_indent_depth_for_test(usize::MAX);
    continuation_overflow.begin_layout(&layout).unwrap();
    continuation_overflow.indent().unwrap();
    assert_eq!(
        continuation_overflow.soft_break(),
        Err(RenderError::ContinuationIndentOverflow.into())
    );

    assert_eq!(
        unbalanced.end_layout(&layout),
        Err(RenderError::UnbalancedLayoutIndent {
            path: RenderPath::Pretty
        }
        .into())
    );

    let preferred_comma_layout =
        LayoutBlock::consistent(LayoutBreakMode::Space, "", "", "(", ")", Vec::new())
            .with_trailing_comma(TrailingCommaPolicy::IfBroken)
            .with_preferred_inner_breaks();
    let mut preferred_overflow = PrettyAdapter::new("  ", 80);
    preferred_overflow
        .begin_layout(&preferred_comma_layout)
        .unwrap();
    preferred_overflow
        .layout_edge(LayoutEdge::OpenIndent)
        .unwrap();
    preferred_overflow.layout_edge(LayoutEdge::Open).unwrap();
    preferred_overflow.hard_break().unwrap();
    preferred_overflow
        .layout_edge(LayoutEdge::CloseDedent)
        .unwrap();
    preferred_overflow.layout_edge(LayoutEdge::Close).unwrap();
    preferred_overflow.set_indent_depth_for_test(usize::MAX);
    assert_eq!(
        preferred_overflow.end_layout(&preferred_comma_layout),
        Err(RenderError::ContinuationIndentOverflow.into())
    );
}

#[test]
fn multiline_type_continuations_use_block_indent_once() {
    let required = |name| CallableParam::Single {
        name: None,
        type_name: TypeName::primitive(name),
        presence: CallableParamPresence::Required,
    };
    let compound_types = [
        TypeName::application(
            TypeName::primitive("Result"),
            vec![
                TypeArgument::Single(TypeName::primitive("VeryLongSuccess")),
                TypeArgument::Single(TypeName::primitive("VeryLongFailure")),
            ],
        ),
        TypeName::union(vec![
            TypeName::primitive("VeryLongSuccess"),
            TypeName::primitive("VeryLongFailure"),
        ]),
        TypeName::tuple(vec![
            TypeName::primitive("VeryLongSuccess"),
            TypeName::primitive("VeryLongFailure"),
        ]),
        TypeName::callable(
            vec![required("VeryLongSuccess"), required("VeryLongFailure")],
            vec![TypeName::primitive("VeryLongReturn")],
        ),
    ];

    for compound_type in compound_types {
        let direct = CodeBlock::of("%>value: %T%<", (compound_type.clone(),)).unwrap();
        let pretty = CodeBlock::of("marker%W\n%>value: %T%<", (compound_type,)).unwrap();

        for block in [&direct, &pretty] {
            let output = render_block(block, 20);
            let continuation = output
                .lines()
                .find(|line| line.contains("VeryLongFailure"))
                .unwrap();
            assert!(
                continuation.starts_with("  "),
                "type continuation should preserve its block indentation:\n{output}"
            );
            assert!(
                !continuation.starts_with("      "),
                "type continuation should not duplicate type indentation:\n{output}"
            );
        }
    }
}

#[test]
fn lowered_infix_type_sequences_break_consistently() {
    let union = TypeName::union(vec![
        TypeName::primitive("Alpha"),
        TypeName::primitive("Beta"),
        TypeName::primitive("Gamma"),
    ]);
    let block = CodeBlock::of("type Value = %T", (union,)).unwrap();

    assert_eq!(
        render_block(&block, 20),
        "type Value = Alpha\n| Beta\n| Gamma"
    );
}

#[test]
fn renderer_state_is_local_after_post_rewrite_validation_error() {
    let lang = TestLang {
        indent: "  ",
        multiline_strings: false,
        reject_bad_after_rewrite: true,
        opaque_comments: false,
    };
    let imports = ImportGroup::new();
    let renderer = CodeRenderer::new(&lang, &imports, 80);

    let bad = CodeBlock::of("bad", ()).unwrap();
    assert_eq!(
        renderer.render(&bad).unwrap_err().source_preparation(),
        Some(&SourcePreparationError::InvalidRewrittenSource {
            context: "standalone".to_owned(),
            violation: StructureViolation::UnbalancedIndent { depth: -1 },
        })
    );

    let good = CodeBlock::of("good", ()).unwrap();
    assert_eq!(renderer.render(&good).unwrap(), "good");
}

#[test]
fn renderer_state_is_local_after_checked_rewrite_error() {
    #[derive(Debug)]
    struct CheckedRewriteLang;

    impl RendererLang for CheckedRewriteLang {
        fn file_extension(&self) -> &str {
            "checked"
        }

        fn line_comment_prefix(&self) -> &str {
            "//"
        }

        fn try_rewrite_nodes(&self, nodes: &mut Vec<CodeNode>) -> Result<(), SigilStitchError> {
            crate::lang::rewrite::try_walk_nodes_mut(nodes, |slice| {
                if slice
                    .iter()
                    .any(|node| matches!(node, CodeNode::Literal(text) if text.contains("fail")))
                {
                    slice.push(CodeNode::Dedent);
                    return Err(SourcePreparationError::RewriteRejected {
                        language: self.file_extension().to_owned(),
                        reason: "rejected by checked rewrite".to_string(),
                    }
                    .into());
                }
                Ok(())
            })
        }
    }

    let lang = CheckedRewriteLang;
    let imports = ImportGroup::new();
    let renderer = CodeRenderer::new(&lang, &imports, 8);

    for bad in [
        CodeBlock::of("fail direct", ()).unwrap(),
        CodeBlock::of("fail%Wpretty", ()).unwrap(),
    ] {
        assert!(matches!(
            renderer.render(&bad).unwrap_err().source_preparation(),
            Some(SourcePreparationError::RewriteRejected { language, reason })
                if language == "checked" && reason == "rejected by checked rewrite"
        ));
    }

    let good = CodeBlock::of("list(%>%Walpha,%Wbeta%<)", ()).unwrap();
    assert_eq!(renderer.render(&good).unwrap(), "list(\n  alpha,\n  beta)");
}

#[test]
fn renderer_state_is_local_between_successful_calls() {
    let lang = test_lang("  ");
    let imports = ImportGroup::new();
    let renderer = CodeRenderer::new(&lang, &imports, 8);

    let first = CodeBlock::of("first", ()).unwrap();
    assert_eq!(renderer.render(&first).unwrap(), "first");

    let second = CodeBlock::of("list(%>%Walpha,%Wbeta%<)", ()).unwrap();
    assert_eq!(
        renderer.render(&second).unwrap(),
        "list(\n  alpha,\n  beta)"
    );
}

#[test]
fn layout_indentation_matches_across_direct_and_pretty_adapters() {
    let plain = CodeBlock::__sigil_layout(
        CodeBlock::of("value", ()).unwrap(),
        true,
        false,
        "",
        "",
        "",
        "",
    );
    assert_eq!(render_block(&plain, 80), "value");
    assert_eq!(
        render_block(&CodeBlock::of("%L%Wtail", (plain,)).unwrap(), 80),
        "value tail"
    );

    let multiline = CodeBlock::__sigil_layout(
        CodeBlock::of("first\nsecond", ()).unwrap(),
        true,
        false,
        "(",
        ")",
        "(",
        ")",
    );
    assert_eq!(render_block(&multiline, 80), "(first\nsecond)");
    assert_eq!(
        render_block(&CodeBlock::of("%L%Wtail", (multiline,)).unwrap(), 80),
        "(first\nsecond) tail"
    );

    let nested_indented = CodeBlock::of("%>inner\nline%<", ()).unwrap();
    let layout_with_nested = CodeBlock {
        nodes: vec![CodeNode::Layout(LayoutBlock::consistent(
            LayoutBreakMode::Space,
            "(",
            ")",
            "(",
            ")",
            vec![
                CodeNode::Indent,
                CodeNode::Nested(nested_indented),
                CodeNode::Sequence(vec![
                    CodeNode::Newline,
                    CodeNode::Indent,
                    CodeNode::Literal("seq".to_string()),
                    CodeNode::Dedent,
                ]),
                CodeNode::Dedent,
            ],
        ))],
    };
    let direct = render_block(&layout_with_nested, 80);
    let pretty = render_block(
        &CodeBlock::of("%L%Wtail", (layout_with_nested,)).unwrap(),
        80,
    );
    assert_eq!(direct, "(inner\n  line\n  seq)");
    assert_eq!(pretty, "(inner\n  line\n  seq) tail");
}

#[test]
fn layout_with_broken_alternatives_without_soft_break_selects_pretty_adapter() {
    let diff_delimiters = CodeBlock {
        nodes: vec![CodeNode::Layout(LayoutBlock::consistent(
            LayoutBreakMode::Space,
            "",
            "",
            "(",
            ")",
            vec![CodeNode::Literal("very_long_expression".to_string())],
        ))],
    };
    assert_eq!(render_block(&diff_delimiters, 80), "very_long_expression");
    assert_eq!(render_block(&diff_delimiters, 8), "(very_long_expression)");

    let multiline_delimiters = CodeBlock {
        nodes: vec![CodeNode::Layout(LayoutBlock::consistent(
            LayoutBreakMode::Space,
            "",
            "",
            "(",
            ")",
            vec![
                CodeNode::Literal("alpha".to_string()),
                CodeNode::Newline,
                CodeNode::Literal("beta".to_string()),
            ],
        ))],
    };
    assert_eq!(render_block(&multiline_delimiters, 80), "(alpha\nbeta)");

    let conditional_comma = CodeBlock {
        nodes: vec![CodeNode::Layout(
            LayoutBlock::consistent(
                LayoutBreakMode::Space,
                "(",
                ")",
                "(",
                ")",
                vec![CodeNode::Literal("very_long_item".to_string())],
            )
            .with_trailing_comma(TrailingCommaPolicy::IfBroken),
        )],
    };
    assert_eq!(render_block(&conditional_comma, 80), "(very_long_item)");
    assert_eq!(render_block(&conditional_comma, 8), "(very_long_item,)");

    let forced_conditional_comma = CodeBlock {
        nodes: vec![CodeNode::Layout(
            LayoutBlock::consistent(
                LayoutBreakMode::Space,
                "(",
                ")",
                "(",
                ")",
                vec![CodeNode::Literal("item".to_string())],
            )
            .with_trailing_comma(TrailingCommaPolicy::IfBroken)
            .with_force_break(true),
        )],
    };
    assert_eq!(render_block(&forced_conditional_comma, 80), "(item,)");
}

#[test]
fn indented_layout_prefixes_suffixes_and_edges_preserve_indentation() {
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
    assert_eq!(render_block(&indented_edged, 80), "  (alpha, beta)");
    assert_eq!(
        render_block(&indented_edged, 10),
        "  (\n    alpha,\n    beta,\n  )"
    );

    let infix = CodeBlock::__sigil_layout_with_edges(
        CodeBlock::of("alpha%W| beta", ()).unwrap(),
        true,
        false,
        true,
        false,
        "",
        "",
        "(",
        ")",
    );
    let indented_infix = CodeBlock::of("%>%L%<", (infix,)).unwrap();
    assert_eq!(render_block(&indented_infix, 80), "  alpha | beta");
    assert_eq!(
        render_block(&indented_infix, 10),
        "  (\n    alpha\n    | beta\n  )"
    );

    let coupled = CodeBlock::of("alpha,%Wbeta", ())
        .unwrap()
        .__sigil_coupled_layout(")", TrailingCommaPolicy::IfBroken, false);
    let indented_coupled = CodeBlock::of("%>%L%<", (coupled,)).unwrap();
    assert_eq!(render_block(&indented_coupled, 80), "  alpha, beta)");
    assert_eq!(
        render_block(&indented_coupled, 10),
        "\n    alpha,\n    beta,\n  )"
    );

    let forced_prefix = CodeBlock {
        nodes: vec![
            CodeNode::Indent,
            CodeNode::Layout(
                LayoutBlock::consistent(
                    LayoutBreakMode::Space,
                    "flat(",
                    ")",
                    "broken(",
                    ")",
                    vec![CodeNode::Literal("alpha".to_string()), CodeNode::Newline],
                )
                .with_trailing_comma(TrailingCommaPolicy::IfBroken)
                .with_force_break(true),
            ),
            CodeNode::Dedent,
        ],
    };
    assert_eq!(render_block(&forced_prefix, 80), "  broken(alpha\n  ,)");

    let newline_before_if_broken_comma = CodeBlock {
        nodes: vec![
            CodeNode::Indent,
            CodeNode::Layout(
                LayoutBlock::consistent(
                    LayoutBreakMode::Space,
                    "(",
                    ")",
                    "(",
                    ")",
                    vec![CodeNode::Literal("alpha".to_string()), CodeNode::Newline],
                )
                .with_trailing_comma(TrailingCommaPolicy::IfBroken),
            ),
            CodeNode::Literal(";".to_string()),
            CodeNode::Dedent,
        ],
    };
    assert_eq!(
        render_block(&newline_before_if_broken_comma, 80),
        "  (alpha\n  ,);"
    );

    let multiline_delims = CodeBlock {
        nodes: vec![
            CodeNode::Indent,
            CodeNode::Layout(LayoutBlock::consistent(
                LayoutBreakMode::Space,
                "(\n",
                "\n)",
                "[\n\n",
                "\n]",
                vec![CodeNode::Literal("item".to_string())],
            )),
            CodeNode::Dedent,
        ],
    };
    assert_eq!(render_block(&multiline_delims, 80), "  [\n\n  item\n  ]");

    let leading_newline_delims = CodeBlock {
        nodes: vec![
            CodeNode::Indent,
            CodeNode::Layout(
                LayoutBlock::consistent(
                    LayoutBreakMode::Space,
                    "\n(",
                    "\n",
                    "\n(",
                    "\n",
                    vec![CodeNode::Literal("item".to_string())],
                )
                .with_force_break(true),
            ),
            CodeNode::Literal("next".to_string()),
            CodeNode::Dedent,
        ],
    };
    assert_eq!(
        render_block(&leading_newline_delims, 80),
        "\n  (item\n  next"
    );
}

#[test]
fn preferred_layout_handles_leading_indent_force_break_and_trailing_comma() {
    let body = CodeBlock::of("first_value\n\nsecond_value", ()).unwrap();
    let layout = LayoutBlock::consistent(LayoutBreakMode::Space, "", "", "(", ")", body.nodes)
        .with_preferred_inner_breaks();
    let indented = CodeBlock::of(
        "%>%L%<",
        CodeBlock {
            nodes: vec![CodeNode::Layout(layout)],
        },
    )
    .unwrap();
    let lang = test_lang("\t");
    let imports = ImportGroup::new();
    assert_eq!(
        CodeRenderer::new(&lang, &imports, 80)
            .render(&indented)
            .unwrap(),
        "\tfirst_value\n\n\tsecond_value"
    );
    assert_eq!(
        CodeRenderer::new(&lang, &imports, 10)
            .render(&indented)
            .unwrap(),
        "\t(\n\t\tfirst_value\n\n\t\tsecond_value\n\t)"
    );

    let forced_comma = LayoutBlock::consistent(
        LayoutBreakMode::Space,
        "",
        "",
        "(",
        ")",
        vec![CodeNode::Literal("value".to_string())],
    )
    .with_trailing_comma(TrailingCommaPolicy::IfBroken)
    .with_force_break(true)
    .with_preferred_inner_breaks();
    let forced_block = CodeBlock {
        nodes: vec![
            CodeNode::Indent,
            CodeNode::Layout(forced_comma),
            CodeNode::Literal("!".to_string()),
            CodeNode::Dedent,
        ],
    };
    assert_eq!(render_block(&forced_block, 80), "  (\n    value,\n  )!");

    let trailing_newline_body = LayoutBlock::consistent(
        LayoutBreakMode::Space,
        "",
        ")",
        "(",
        ")",
        vec![CodeNode::Literal("value".to_string()), CodeNode::Newline],
    )
    .with_preferred_inner_breaks();
    let trailing_newline_block = CodeBlock {
        nodes: vec![
            CodeNode::Indent,
            CodeNode::Layout(trailing_newline_body),
            CodeNode::Dedent,
        ],
    };
    assert_eq!(render_block(&trailing_newline_block, 80), "  value\n  )");

    let empty_prefix_wrapped = LayoutBlock::consistent(
        LayoutBreakMode::Space,
        "",
        "",
        "",
        "",
        vec![CodeNode::Literal("very_long_value".to_string())],
    )
    .with_preferred_inner_breaks();
    let empty_prefix_block = CodeBlock {
        nodes: vec![
            CodeNode::Indent,
            CodeNode::Layout(empty_prefix_wrapped),
            CodeNode::Dedent,
        ],
    };
    assert_eq!(render_block(&empty_prefix_block, 80), "  very_long_value");
    assert_eq!(
        render_block(&empty_prefix_block, 6),
        "\n    very_long_value\n"
    );
}

#[test]
fn pretty_adapter_rejects_mismatched_group_and_layout_ends() {
    let layout = LayoutBlock::consistent(LayoutBreakMode::Space, "", "", "", "", Vec::new());

    let mut group_as_layout = PrettyAdapter::new("  ", 80);
    group_as_layout
        .begin_group(LayoutGroup::IndependentBreaks)
        .unwrap();
    assert_eq!(
        group_as_layout.end_layout(&layout),
        Err(RenderError::UnmatchedLayoutEnd {
            path: RenderPath::Pretty
        }
        .into())
    );

    let mut layout_as_group = PrettyAdapter::new("  ", 80);
    layout_as_group.begin_layout(&layout).unwrap();
    assert_eq!(
        layout_as_group.end_group(),
        Err(RenderError::UnmatchedGroupEnd {
            path: RenderPath::Pretty
        }
        .into())
    );

    let incomplete_preferred =
        LayoutBlock::consistent(LayoutBreakMode::Space, "", "", "(", ")", Vec::new())
            .with_preferred_inner_breaks();
    let mut incomplete = PrettyAdapter::new("  ", 80);
    incomplete.begin_layout(&incomplete_preferred).unwrap();
    assert_eq!(
        incomplete.end_layout(&incomplete_preferred),
        Err(RenderError::IncompletePreferredEdges.into())
    );
}

#[test]
fn asymmetric_layout_delimiters_and_commas_preserve_indentation() {
    let broken_comma_no_suffix = CodeBlock {
        nodes: vec![
            CodeNode::Indent,
            CodeNode::Layout(
                LayoutBlock::consistent(
                    LayoutBreakMode::Space,
                    "",
                    "",
                    "",
                    "",
                    vec![CodeNode::Literal("alpha".to_string()), CodeNode::Newline],
                )
                .with_trailing_comma(TrailingCommaPolicy::IfBroken),
            ),
            CodeNode::Literal("next".to_string()),
            CodeNode::Dedent,
        ],
    };
    assert_eq!(
        render_block(&broken_comma_no_suffix, 80),
        "  alpha\n  ,next"
    );

    let empty_flat_broken_suffix = CodeBlock {
        nodes: vec![
            CodeNode::Indent,
            CodeNode::Layout(
                LayoutBlock::consistent(LayoutBreakMode::Space, "", "", "", ")", Vec::new())
                    .with_trailing_comma(TrailingCommaPolicy::IfBroken),
            ),
            CodeNode::Literal("next".to_string()),
            CodeNode::Dedent,
        ],
    };
    assert_eq!(render_block(&empty_flat_broken_suffix, 80), "  next");

    let empty_flat_before_newline = CodeBlock {
        nodes: vec![
            CodeNode::Indent,
            CodeNode::Layout(LayoutBlock::consistent(
                LayoutBreakMode::Space,
                "",
                "",
                "",
                ")",
                Vec::new(),
            )),
            CodeNode::Newline,
            CodeNode::Dedent,
        ],
    };
    assert_eq!(render_block(&empty_flat_before_newline, 80), "\n");

    let leading_newline_broken_prefix = CodeBlock {
        nodes: vec![
            CodeNode::Indent,
            CodeNode::Layout(LayoutBlock::consistent(
                LayoutBreakMode::Space,
                "(",
                ")",
                "\n(",
                ")",
                vec![CodeNode::Literal("very_long_item".to_string())],
            )),
            CodeNode::Dedent,
        ],
    };
    assert_eq!(
        render_block(&leading_newline_broken_prefix, 80),
        "  (very_long_item)"
    );
    assert_eq!(
        render_block(&leading_newline_broken_prefix, 8),
        "\n  (very_long_item)"
    );

    let trailing_newline_broken_prefix = CodeBlock {
        nodes: vec![
            CodeNode::Indent,
            CodeNode::Layout(LayoutBlock::consistent(
                LayoutBreakMode::Space,
                "(",
                ")",
                "(\n",
                "\n)",
                vec![CodeNode::Literal("very_long_item".to_string())],
            )),
            CodeNode::Dedent,
        ],
    };
    assert_eq!(
        render_block(&trailing_newline_broken_prefix, 80),
        "  (very_long_item)"
    );
    assert_eq!(
        render_block(&trailing_newline_broken_prefix, 8),
        "  (\n  very_long_item\n  )"
    );

    let broken_suffix_leading_newline = CodeBlock {
        nodes: vec![
            CodeNode::Indent,
            CodeNode::Layout(LayoutBlock::consistent(
                LayoutBreakMode::Space,
                "",
                ")",
                "",
                "\n)",
                vec![CodeNode::Literal("a".to_string()), CodeNode::Newline],
            )),
            CodeNode::Dedent,
        ],
    };
    assert_eq!(
        render_block(&broken_suffix_leading_newline, 80),
        "  a\n\n  )"
    );

    let empty_preferred =
        LayoutBlock::consistent(LayoutBreakMode::Space, "", "", "(", ")", Vec::new())
            .with_preferred_inner_breaks();
    let after_empty_preferred = CodeBlock {
        nodes: vec![
            CodeNode::Indent,
            CodeNode::Layout(empty_preferred),
            CodeNode::Literal("next".to_string()),
            CodeNode::Dedent,
        ],
    };
    assert_eq!(render_block(&after_empty_preferred, 80), "  next");

    let preferred_leading_newline = LayoutBlock::consistent(
        LayoutBreakMode::Space,
        "",
        "",
        "(",
        ")",
        vec![CodeNode::Newline, CodeNode::Literal("foo".to_string())],
    )
    .with_preferred_inner_breaks();
    let preferred_leading_newline_block = CodeBlock {
        nodes: vec![
            CodeNode::Indent,
            CodeNode::Layout(preferred_leading_newline),
            CodeNode::Dedent,
        ],
    };
    assert_eq!(
        render_block(&preferred_leading_newline_block, 80),
        "\n  foo"
    );

    let preferred_wrapped_newline_comma = LayoutBlock::consistent(
        LayoutBreakMode::Space,
        "",
        "",
        "(",
        ")",
        vec![CodeNode::Literal("value".to_string()), CodeNode::Newline],
    )
    .with_trailing_comma(TrailingCommaPolicy::IfBroken)
    .with_force_break(true)
    .with_preferred_inner_breaks();
    let preferred_wrapped_block = CodeBlock {
        nodes: vec![
            CodeNode::Indent,
            CodeNode::Layout(preferred_wrapped_newline_comma),
            CodeNode::Dedent,
        ],
    };
    assert_eq!(
        render_block(&preferred_wrapped_block, 80),
        "  (\n    value\n    ,\n  )"
    );

    let preferred_multiline_flat_prefix = LayoutBlock::consistent(
        LayoutBreakMode::Space,
        "(\n",
        ")",
        "(",
        ")",
        vec![CodeNode::Literal("value".to_string())],
    )
    .with_preferred_inner_breaks();
    let preferred_multiline_block = CodeBlock {
        nodes: vec![
            CodeNode::Indent,
            CodeNode::Layout(preferred_multiline_flat_prefix),
            CodeNode::Dedent,
        ],
    };
    assert_eq!(
        render_block(&preferred_multiline_block, 80),
        "  (\n  value)"
    );
}

#[test]
fn nested_groups_soft_breaks_and_preferred_layouts_preserve_indentation_and_clean_lines() {
    // Nested/Sequence/forced Layout with mid-body newline inside PreferInner
    // must not falsely mark starts_with_newline and drop leading indentation.
    let nested_multiline = CodeBlock::of("first_value\nsecond_value", ()).unwrap();
    let preferred_nested = LayoutBlock::consistent(
        LayoutBreakMode::Space,
        "",
        "",
        "(",
        ")",
        vec![CodeNode::Nested(nested_multiline)],
    )
    .with_preferred_inner_breaks();
    assert_eq!(
        render_block(
            &CodeBlock {
                nodes: vec![
                    CodeNode::Indent,
                    CodeNode::Layout(preferred_nested),
                    CodeNode::Dedent,
                ],
            },
            80,
        ),
        "  first_value\n  second_value"
    );

    let preferred_with_forced_inner = LayoutBlock::consistent(
        LayoutBreakMode::Space,
        "",
        "",
        "(",
        ")",
        vec![CodeNode::Layout(
            LayoutBlock::consistent(
                LayoutBreakMode::Space,
                "[",
                "]",
                "[",
                "]",
                vec![CodeNode::Literal("item".to_string())],
            )
            .with_force_break(true),
        )],
    )
    .with_preferred_inner_breaks();
    assert_eq!(
        render_block(
            &CodeBlock {
                nodes: vec![
                    CodeNode::Indent,
                    CodeNode::Layout(preferred_with_forced_inner),
                    CodeNode::Dedent,
                ],
            },
            80,
        ),
        "  [item]"
    );

    // Trailing SoftBreak inside Nested keeps indentation for following sibling.
    let nested_trailing_break = CodeBlock {
        nodes: vec![
            CodeNode::Indent,
            CodeNode::Nested(CodeBlock {
                nodes: vec![
                    CodeNode::Literal("very_long_first_token".to_string()),
                    CodeNode::SoftBreak,
                ],
            }),
            CodeNode::Literal("very_long_second_token".to_string()),
            CodeNode::Dedent,
        ],
    };
    assert_eq!(
        render_block(&nested_trailing_break, 10),
        "  very_long_first_token\n  very_long_second_token"
    );

    // Leading SoftBreak, nested newlines, and empty bodies with asymmetric delimiters.
    let soft_break_no_dangling = CodeBlock {
        nodes: vec![
            CodeNode::Indent,
            CodeNode::Layout(LayoutBlock::consistent(
                LayoutBreakMode::Empty,
                "(",
                ")",
                "(\n",
                ")",
                vec![
                    CodeNode::Indent,
                    CodeNode::SoftBreak,
                    CodeNode::Literal("very_long_identifier".to_string()),
                    CodeNode::Dedent,
                    CodeNode::SoftBreak,
                ],
            )),
            CodeNode::Dedent,
        ],
    };
    assert_eq!(
        render_block(&soft_break_no_dangling, 10),
        "  (\n\n    very_long_identifier\n  )"
    );

    let nested_leading_newline = CodeBlock {
        nodes: vec![
            CodeNode::Indent,
            CodeNode::Layout(LayoutBlock::consistent(
                LayoutBreakMode::Space,
                "(",
                ")",
                "(\n",
                ")",
                vec![
                    CodeNode::Nested(CodeBlock {
                        nodes: vec![CodeNode::Literal("\nfoo".to_string())],
                    }),
                    CodeNode::Literal("bar".to_string()),
                ],
            )),
            CodeNode::Dedent,
        ],
    };
    assert_eq!(
        render_block(&nested_leading_newline, 80),
        "  (\n\n  foobar)"
    );

    let empty_body_broken_trailing = CodeBlock {
        nodes: vec![
            CodeNode::Indent,
            CodeNode::Layout(LayoutBlock::consistent(
                LayoutBreakMode::Space,
                "(",
                ")",
                "(\n",
                ")",
                Vec::new(),
            )),
            CodeNode::Dedent,
        ],
    };
    assert_eq!(render_block(&empty_body_broken_trailing, 2), "  (\n  )");

    let empty_body_empty_broken_prefix = CodeBlock {
        nodes: vec![
            CodeNode::Indent,
            CodeNode::Layout(LayoutBlock::consistent(
                LayoutBreakMode::Space,
                "(",
                ")",
                "",
                ")",
                Vec::new(),
            )),
            CodeNode::Dedent,
        ],
    };
    assert_eq!(render_block(&empty_body_empty_broken_prefix, 2), "  )");

    // Empty-break layout with suffix inside PreferInner + no dangling indent before \n.
    let inner_suffix_only = LayoutBlock::consistent(
        LayoutBreakMode::Empty,
        "",
        ")",
        "",
        ")",
        vec![CodeNode::SoftBreak],
    );
    let outer_preferred = LayoutBlock::consistent(
        LayoutBreakMode::Space,
        "",
        "",
        "[",
        "]",
        vec![CodeNode::Layout(inner_suffix_only)],
    )
    .with_preferred_inner_breaks();
    assert_eq!(
        render_block(
            &CodeBlock {
                nodes: vec![
                    CodeNode::Indent,
                    CodeNode::Layout(outer_preferred),
                    CodeNode::Dedent,
                ],
            },
            80,
        ),
        "  )"
    );

    let empty_soft_break_before_newline = CodeBlock {
        nodes: vec![
            CodeNode::Indent,
            CodeNode::Layout(LayoutBlock::consistent(
                LayoutBreakMode::Empty,
                "",
                "",
                "",
                "",
                vec![CodeNode::SoftBreak],
            )),
            CodeNode::Newline,
            CodeNode::Dedent,
        ],
    };
    assert_eq!(render_block(&empty_soft_break_before_newline, 80), "\n");

    let broken_suffix_newline_after_soft_break = CodeBlock {
        nodes: vec![
            CodeNode::Indent,
            CodeNode::Layout(LayoutBlock::consistent(
                LayoutBreakMode::Space,
                "(",
                ")",
                "(",
                "\n)",
                vec![
                    CodeNode::Literal("very_long_value".to_string()),
                    CodeNode::SoftBreak,
                ],
            )),
            CodeNode::Dedent,
        ],
    };
    assert_eq!(
        render_block(&broken_suffix_newline_after_soft_break, 10),
        "  (very_long_value\n\n  )"
    );

    // PreferInner trailing newline with empty flat_suffix, empty body after
    // multiline flat_prefix, and PreferInner nested inside an outer Layout continuation.
    let preferred_trailing_nl = LayoutBlock::consistent(
        LayoutBreakMode::Space,
        "",
        "",
        "(",
        ")",
        vec![CodeNode::Literal("value".to_string()), CodeNode::Newline],
    )
    .with_preferred_inner_breaks();
    assert_eq!(
        render_block(
            &CodeBlock {
                nodes: vec![
                    CodeNode::Indent,
                    CodeNode::Layout(preferred_trailing_nl),
                    CodeNode::Literal("next".to_string()),
                    CodeNode::Dedent,
                ],
            },
            80,
        ),
        "  value\n  next"
    );

    let preferred_empty_after_nl_prefix =
        LayoutBlock::consistent(LayoutBreakMode::Space, "(\n", ")", "(", ")", Vec::new())
            .with_preferred_inner_breaks();
    assert_eq!(
        render_block(
            &CodeBlock {
                nodes: vec![
                    CodeNode::Indent,
                    CodeNode::Layout(preferred_empty_after_nl_prefix),
                    CodeNode::Dedent,
                ],
            },
            80,
        ),
        "  (\n  )"
    );

    let nested_preferred_in_layout = LayoutBlock::consistent(
        LayoutBreakMode::Space,
        "",
        "",
        "(",
        ")",
        vec![CodeNode::Literal("value".to_string()), CodeNode::Newline],
    )
    .with_trailing_comma(TrailingCommaPolicy::IfBroken)
    .with_force_break(true)
    .with_preferred_inner_breaks();
    let outer_call = LayoutBlock::consistent(
        LayoutBreakMode::Empty,
        "call(",
        ")",
        "call(",
        ")",
        vec![
            CodeNode::Indent,
            CodeNode::SoftBreak,
            CodeNode::Layout(nested_preferred_in_layout),
            CodeNode::Dedent,
            CodeNode::SoftBreak,
        ],
    );
    assert_eq!(
        render_block(
            &CodeBlock {
                nodes: vec![CodeNode::Layout(outer_call)],
            },
            80,
        ),
        "call(\n  (\n    value\n    ,\n  )\n)"
    );
}

#[test]
fn layout_leading_probes_coupled_always_comma_and_preferred_suffix_edges_are_covered() {
    let preferred_empty_inline_suffix =
        LayoutBlock::consistent(LayoutBreakMode::Space, "", ")", "(", ")", Vec::new())
            .with_preferred_inner_breaks();
    assert_eq!(
        render_block(
            &CodeBlock {
                nodes: vec![
                    CodeNode::Indent,
                    CodeNode::Layout(preferred_empty_inline_suffix),
                    CodeNode::Dedent,
                ],
            },
            80,
        ),
        "  )"
    );

    let preferred_empty_newline_suffix =
        LayoutBlock::consistent(LayoutBreakMode::Space, "", "\n)", "(", "\n)", Vec::new())
            .with_preferred_inner_breaks();
    assert_eq!(
        render_block(
            &CodeBlock {
                nodes: vec![
                    CodeNode::Indent,
                    CodeNode::Layout(preferred_empty_newline_suffix),
                    CodeNode::Dedent,
                ],
            },
            80,
        ),
        "\n  )"
    );

    let preferred_leading_newline_flat_prefix = LayoutBlock::consistent(
        LayoutBreakMode::Space,
        "\n(",
        "\n",
        "\n(",
        "\n",
        vec![CodeNode::Literal("item".to_string())],
    )
    .with_preferred_inner_breaks();
    assert_eq!(
        render_block(
            &CodeBlock {
                nodes: vec![
                    CodeNode::Indent,
                    CodeNode::Layout(preferred_leading_newline_flat_prefix),
                    CodeNode::Dedent,
                ],
            },
            80,
        ),
        "\n  (item\n"
    );

    let preferred_forced_empty_broken_prefix = LayoutBlock::consistent(
        LayoutBreakMode::Space,
        "",
        "",
        "",
        "",
        vec![CodeNode::Newline, CodeNode::Literal("item".to_string())],
    )
    .with_force_break(true)
    .with_preferred_inner_breaks();
    assert_eq!(
        render_block(
            &CodeBlock {
                nodes: vec![
                    CodeNode::Indent,
                    CodeNode::Layout(preferred_forced_empty_broken_prefix),
                    CodeNode::Dedent,
                ],
            },
            80,
        ),
        "\n\n    item\n"
    );

    let flat_trailing_only = CodeBlock {
        nodes: vec![
            CodeNode::Indent,
            CodeNode::Layout(LayoutBlock::consistent(
                LayoutBreakMode::Space,
                "(\n",
                ")",
                "(",
                ")",
                vec![CodeNode::Literal("item".to_string())],
            )),
            CodeNode::Dedent,
        ],
    };
    assert_eq!(render_block(&flat_trailing_only, 80), "  (item)");

    let inline_empty_broken_prefix = CodeBlock {
        nodes: vec![
            CodeNode::Literal("x = ".to_string()),
            CodeNode::Layout(LayoutBlock::consistent(
                LayoutBreakMode::Space,
                "(",
                ")",
                "",
                ")",
                vec![CodeNode::Literal("very_long_item".to_string())],
            )),
        ],
    };
    assert_eq!(
        render_block(&inline_empty_broken_prefix, 80),
        "x = (very_long_item)"
    );
    assert_eq!(
        render_block(&inline_empty_broken_prefix, 8),
        "x = very_long_item)"
    );

    let coupled_always = CodeBlock::of("alpha,%Wbeta", ())
        .unwrap()
        .__sigil_coupled_layout(")", TrailingCommaPolicy::Always, false);
    assert_eq!(
        render_block(&CodeBlock::of("%>(%L%<", (coupled_always,)).unwrap(), 80),
        "  (\n    alpha,\n    beta,\n  )"
    );

    let pending_break_newline_suffix = CodeBlock {
        nodes: vec![
            CodeNode::Indent,
            CodeNode::Layout(LayoutBlock::consistent(
                LayoutBreakMode::Empty,
                "\n(",
                "\n",
                "\n[",
                "\n",
                vec![CodeNode::Literal("a".to_string()), CodeNode::SoftBreak],
            )),
            CodeNode::Dedent,
        ],
    };
    assert_eq!(
        render_block(&pending_break_newline_suffix, 80),
        "\n  [a\n\n"
    );

    // Exercise every branch of leading_content through non-preferred outer layouts.
    let leading_newline_node = CodeBlock {
        nodes: vec![
            CodeNode::Indent,
            CodeNode::Layout(LayoutBlock::consistent(
                LayoutBreakMode::Space,
                "(",
                ")",
                "(\n",
                ")",
                vec![CodeNode::Newline, CodeNode::Literal("foo".to_string())],
            )),
            CodeNode::Dedent,
        ],
    };
    assert_eq!(render_block(&leading_newline_node, 80), "  (\n\n  foo)");

    let leading_empty_containers_and_sequence = CodeBlock {
        nodes: vec![
            CodeNode::Indent,
            CodeNode::Layout(LayoutBlock::consistent(
                LayoutBreakMode::Space,
                "(",
                ")",
                "(\n",
                ")",
                vec![
                    CodeNode::Literal(String::new()),
                    CodeNode::Nested(CodeBlock { nodes: Vec::new() }),
                    CodeNode::Sequence(Vec::new()),
                    CodeNode::Sequence(vec![CodeNode::Literal("very_long_seq".to_string())]),
                ],
            )),
            CodeNode::Dedent,
        ],
    };
    assert_eq!(
        render_block(&leading_empty_containers_and_sequence, 8),
        "  (\n  very_long_seq)"
    );

    let leading_inner_layout_variants = [
        (
            CodeNode::Layout(LayoutBlock::consistent(
                LayoutBreakMode::Space,
                "\n[",
                "]",
                "\n[",
                "]",
                Vec::new(),
            )),
            "  (\n\n  [])",
        ),
        (
            CodeNode::Layout(LayoutBlock::consistent(
                LayoutBreakMode::Space,
                "",
                "]",
                "",
                "]",
                Vec::new(),
            )),
            "  (\n  ])",
        ),
        (
            CodeNode::Layout(
                LayoutBlock::consistent(LayoutBreakMode::Space, "", "", "", "\n]", Vec::new())
                    .with_force_break(true),
            ),
            "  (\n\n  ])",
        ),
        (
            CodeNode::Layout(LayoutBlock::consistent(
                LayoutBreakMode::Space,
                "",
                "",
                "",
                "",
                Vec::new(),
            )),
            "  (\n  after)",
        ),
    ];
    for (inner, expected) in leading_inner_layout_variants {
        let mut nodes = vec![inner];
        if expected.contains("after") {
            nodes.push(CodeNode::Literal("after".to_string()));
        }
        let outer = CodeBlock {
            nodes: vec![
                CodeNode::Indent,
                CodeNode::Layout(LayoutBlock::consistent(
                    LayoutBreakMode::Space,
                    "(",
                    ")",
                    "(\n",
                    ")",
                    nodes,
                )),
                CodeNode::Dedent,
            ],
        };
        assert_eq!(render_block(&outer, 2), expected);
    }

    // Forced layout without hardlines must not mark its enclosing layout as broken.
    let forced_inline_child = LayoutBlock::consistent(
        LayoutBreakMode::Space,
        "[",
        "]",
        "[",
        "]",
        vec![CodeNode::Literal("item".to_string())],
    )
    .with_force_break(true);
    let outer_around_forced_inline = CodeBlock {
        nodes: vec![
            CodeNode::Indent,
            CodeNode::Layout(LayoutBlock::consistent(
                LayoutBreakMode::Space,
                "",
                "",
                "(",
                ")\n",
                vec![CodeNode::Layout(forced_inline_child)],
            )),
            CodeNode::Literal("after".to_string()),
            CodeNode::Dedent,
        ],
    };
    assert_eq!(
        render_block(&outer_around_forced_inline, 80),
        "  [item]after"
    );

    // Forced SoftBreak inside a forced PreferInner layout avoids dangling indent on the open line.
    let forced_soft_break_inner = LayoutBlock::new(
        LayoutGroupMode::Independent,
        LayoutBreakMode::Empty,
        "",
        "",
        "",
        "",
        vec![CodeNode::SoftBreak, CodeNode::Literal("item".to_string())],
    )
    .with_force_break(true);
    let preferred_around_forced_break = LayoutBlock::consistent(
        LayoutBreakMode::Space,
        "",
        "",
        "(",
        ")",
        vec![CodeNode::Layout(forced_soft_break_inner)],
    )
    .with_force_break(true)
    .with_preferred_inner_breaks();
    assert_eq!(
        render_block(
            &CodeBlock {
                nodes: vec![
                    CodeNode::Indent,
                    CodeNode::Layout(preferred_around_forced_break),
                    CodeNode::Dedent,
                ],
            },
            80,
        ),
        "  (\n\n    item\n  )"
    );

    // Consecutive Empty soft breaks at line start preserve leading indentation in flat mode.
    let consecutive_empty_breaks = CodeBlock {
        nodes: vec![
            CodeNode::Indent,
            CodeNode::Layout(LayoutBlock::consistent(
                LayoutBreakMode::Empty,
                "",
                "",
                "",
                "",
                vec![
                    CodeNode::SoftBreak,
                    CodeNode::SoftBreak,
                    CodeNode::Literal("x".to_string()),
                ],
            )),
            CodeNode::Dedent,
        ],
    };
    assert_eq!(render_block(&consecutive_empty_breaks, 80), "  x");

    // Outer layout probing a forced preferred child with empty broken_prefix avoids dangling indent.
    let forced_empty_prefix_preferred = LayoutBlock::consistent(
        LayoutBreakMode::Space,
        "",
        "",
        "",
        "",
        vec![CodeNode::Literal("item".to_string())],
    )
    .with_force_break(true)
    .with_preferred_inner_breaks();
    let outer_around_forced_preferred = CodeBlock {
        nodes: vec![
            CodeNode::Indent,
            CodeNode::Layout(LayoutBlock::consistent(
                LayoutBreakMode::Space,
                "(",
                ")",
                "(\n",
                ")",
                vec![CodeNode::Layout(forced_empty_prefix_preferred)],
            )),
            CodeNode::Dedent,
        ],
    };
    assert_eq!(
        render_block(&outer_around_forced_preferred, 2),
        "  (\n\n    item\n  )"
    );
}

#[test]
fn coupled_layout_supports_custom_trailing_separator() {
    let make_object = |nodes| CodeBlock {
        nodes: vec![CodeNode::Layout(
            LayoutBlock::consistent(LayoutBreakMode::Space, "{ ", " }", "{", "}", nodes)
                .with_coupled_edges()
                .with_trailing_separator(TrailingCommaPolicy::IfBroken, ";"),
        )],
    };

    let flat_or_broken = make_object(vec![
        CodeNode::Literal("status: 201".to_string()),
        CodeNode::Literal(";".to_string()),
        CodeNode::SoftBreak,
        CodeNode::Literal("value(): Promise<Problem>".to_string()),
    ]);
    assert_eq!(
        render_block(&flat_or_broken, 80),
        "{ status: 201; value(): Promise<Problem> }"
    );
    assert_eq!(
        render_block(&flat_or_broken, 30),
        "{\n  status: 201;\n  value(): Promise<Problem>;\n}"
    );

    let nested = make_object(vec![
        CodeNode::Literal("meta: ".to_string()),
        make_object(vec![
            CodeNode::Literal("status: 201".to_string()),
            CodeNode::Literal(";".to_string()),
            CodeNode::SoftBreak,
            CodeNode::Literal("ok: true".to_string()),
        ])
        .nodes
        .into_iter()
        .next()
        .unwrap(),
        CodeNode::Literal(";".to_string()),
        CodeNode::SoftBreak,
        CodeNode::Literal("body: User".to_string()),
    ]);
    assert_eq!(
        render_block(&nested, 80),
        "{ meta: { status: 201; ok: true }; body: User }"
    );
    assert_eq!(
        render_block(&nested, 40),
        "{\n  meta: { status: 201; ok: true };\n  body: User;\n}"
    );
    assert_eq!(
        render_block(&nested, 20),
        "{\n  meta: {\n    status: 201;\n    ok: true;\n  };\n  body: User;\n}"
    );

    let single_long = make_object(vec![CodeNode::Literal(
        "veryLongPropertyName: VeryLongValueType".to_string(),
    )]);
    assert_eq!(
        render_block(&single_long, 25),
        "{\n  veryLongPropertyName: VeryLongValueType;\n}"
    );

    let serialized = serde_json::to_value(&flat_or_broken).unwrap();
    let mut without_separator = serialized.clone();
    without_separator["nodes"][0]["Layout"]["recipe"]
        .as_object_mut()
        .unwrap()
        .remove("trailing_separator");
    let decoded: CodeBlock = serde_json::from_value(without_separator).unwrap();
    assert_eq!(
        render_block(&decoded, 30),
        "{\n  status: 201;\n  value(): Promise<Problem>,\n}"
    );
}

#[test]
fn unified_display_width_treats_tabs_as_one_and_matches_unicode_width() {
    assert_eq!(text_display_width("\t"), 1);
    assert_eq!(text_display_width("a\tb"), 3);
    assert_eq!(
        text_display_width("\u{7}a"),
        unicode_width::UnicodeWidthStr::width("\u{7}a")
    );
    assert_eq!(text_display_width("界\t!"), 4);

    let mut direct = DirectAdapter::new("\t", 80);
    direct.indent().unwrap();
    direct.structured_text("x").unwrap();
    assert_eq!(direct.finish().unwrap(), "\tx");

    let tab_soft_break = CodeBlock::of("\ta%Wz", ()).unwrap();
    assert_eq!(render_block(&tab_soft_break, 4), "\ta z");
    assert_eq!(render_block(&tab_soft_break, 3), "\ta\nz");
}

#[test]
fn trailing_same_line_suffix_flips_group_and_adaptive_choice_decisions() {
    let call_body = CodeBlock::of("first_item,%Wsecond_item", ()).unwrap();
    let call = CodeBlock::__sigil_layout_with_edges(
        call_body, true, false, true, true, "call(", ")", "call(", ")",
    );
    let mut statement = CodeBlock::builder();
    statement.add_statement("%L", call.clone());
    let statement = statement.build().unwrap();

    // `call(first_item, second_item)` is 29 columns; `;` brings it to 30.
    assert_eq!(render_block(&call, 29), "call(first_item, second_item)");
    assert_eq!(
        render_block(&statement, 29),
        "call(\n  first_item, second_item\n);\n"
    );
    assert_eq!(
        render_block(&statement, 30),
        "call(first_item, second_item);\n"
    );

    let simple_call = CodeBlock::of("make_value(first, second)", ()).unwrap();
    let preferred =
        LayoutBlock::consistent(LayoutBreakMode::Space, "", "", "(", ")", simple_call.nodes)
            .with_preferred_inner_breaks();
    let mut adaptive_stmt = CodeBlock::builder();
    adaptive_stmt.add_statement(
        "x = %L",
        CodeBlock {
            nodes: vec![CodeNode::Layout(preferred)],
        },
    );
    let adaptive_stmt = adaptive_stmt.build().unwrap();

    // `x = make_value(first, second)` is 29 columns; `;` brings it to 30.
    assert_eq!(
        render_block(&adaptive_stmt, 29),
        "x = (\n  make_value(first, second)\n);\n"
    );
    assert_eq!(
        render_block(&adaptive_stmt, 30),
        "x = make_value(first, second);\n"
    );
}

#[test]
fn all_lines_candidate_rejects_multiline_overflow_and_checks_trailing_suffix() {
    use super::pretty::engine::render;
    use super::pretty::ir::{Candidate, CandidateFit, LayoutProgram, Op};

    let mut program = LayoutProgram::new();
    let a = program.intern_str("a = (");
    let long_line = program.intern_str("    very_long_second_line_value");
    let close = program.intern_str(")");
    let fallback_text = program.intern_str("a = fallback");
    let semi = program.intern_str(";");

    let first_range = program.push_ops([
        Op::Text {
            text: a,
            width: 5,
            indent_at_line_start: true,
        },
        Op::HardLine,
        Op::Text {
            text: long_line,
            width: 31,
            indent_at_line_start: true,
        },
        Op::HardLine,
        Op::Text {
            text: close,
            width: 1,
            indent_at_line_start: true,
        },
    ]);
    let fallback_range = program.push_ops([Op::Text {
        text: fallback_text,
        width: 12,
        indent_at_line_start: true,
    }]);
    let (c_start, c_len) = program
        .push_candidates(&[
            Candidate {
                range: first_range,
                fit: CandidateFit::AllLines,
            },
            Candidate {
                range: fallback_range,
                fit: CandidateFit::Fallback,
            },
        ])
        .unwrap();
    program.root = program.push_ops([
        Op::Choice {
            start: c_start,
            len: c_len,
        },
        Op::Text {
            text: semi,
            width: 1,
            indent_at_line_start: true,
        },
    ]);

    // Line 1 fits at width 20, but line 2 overflows -> chooses fallback.
    assert_eq!(render(&program, "  ", 2, 20).unwrap(), "a = fallback;");
    // At width 31 every line (including final `);`) fits -> chooses candidate 0.
    assert_eq!(
        render(&program, "  ", 2, 31).unwrap(),
        "a = (\n    very_long_second_line_value\n);"
    );

    // Trailing suffix on the final line alone overflows when width is 1 for close + 1 for semi.
    let mut suffix_program = LayoutProgram::new();
    let head = suffix_program.intern_str("f(");
    let body = suffix_program.intern_str("ok");
    let end = suffix_program.intern_str("12345");
    let fb = suffix_program.intern_str("alt");
    let tail = suffix_program.intern_str(";");
    let c0 = suffix_program.push_ops([
        Op::Text {
            text: head,
            width: 2,
            indent_at_line_start: true,
        },
        Op::HardLine,
        Op::Text {
            text: body,
            width: 2,
            indent_at_line_start: true,
        },
        Op::HardLine,
        Op::Text {
            text: end,
            width: 5,
            indent_at_line_start: true,
        },
    ]);
    let c1 = suffix_program.push_ops([Op::Text {
        text: fb,
        width: 3,
        indent_at_line_start: true,
    }]);
    let (cs, cl) = suffix_program
        .push_candidates(&[
            Candidate {
                range: c0,
                fit: CandidateFit::AllLines,
            },
            Candidate {
                range: c1,
                fit: CandidateFit::Fallback,
            },
        ])
        .unwrap();
    suffix_program.root = suffix_program.push_ops([
        Op::Choice { start: cs, len: cl },
        Op::Text {
            text: tail,
            width: 1,
            indent_at_line_start: true,
        },
    ]);
    assert_eq!(render(&suffix_program, "  ", 2, 5).unwrap(), "alt;");
    assert_eq!(
        render(&suffix_program, "  ", 2, 6).unwrap(),
        "f(\nok\n12345;"
    );
}

#[test]
fn if_break_reads_enclosing_group_decision_not_inner_newlines() {
    use super::pretty::engine::render;
    use super::pretty::ir::{LayoutProgram, Op, OpRange};

    let build_program = |inner_hard_break: bool, outer_text: &str| {
        let mut program = LayoutProgram::new();
        let outer_id = program.reserve_group();
        let inner_id = program.reserve_group();
        let broken_mark = program.intern_str("[B]");
        let flat_mark = program.intern_str("[F]");
        let text = program.intern_str(outer_text);
        let mark_broken = program.push_ops([Op::Text {
            text: broken_mark,
            width: 3,
            indent_at_line_start: true,
        }]);
        let mark_flat = program.push_ops([Op::Text {
            text: flat_mark,
            width: 3,
            indent_at_line_start: true,
        }]);
        let mut inner_ops = Vec::new();
        if inner_hard_break {
            inner_ops.push(Op::HardLine);
        }
        inner_ops.push(Op::IfBreak {
            group: outer_id,
            broken: mark_broken,
            flat: mark_flat,
        });
        let inner_body = program.push_ops(inner_ops);
        program.finalize_group(inner_id, inner_body, false);
        let outer_body = program.push_ops([
            Op::Text {
                text,
                width: text_display_width(outer_text),
                indent_at_line_start: true,
            },
            Op::Group {
                id: inner_id,
                body: inner_body,
                force_break: false,
            },
        ]);
        program.finalize_group(outer_id, outer_body, false);
        let _: OpRange = outer_body;
        program.root = program.push_ops([Op::Group {
            id: outer_id,
            body: outer_body,
            force_break: false,
        }]);
        program
    };

    // Inner has a hard line, so outer breaks -> reads [B].
    assert_eq!(
        render(&build_program(true, "a"), "  ", 2, 80).unwrap(),
        "a\n[B]"
    );
    // Outer fits flat -> reads [F].
    assert_eq!(
        render(&build_program(false, "a"), "  ", 2, 80).unwrap(),
        "a[F]"
    );
    // Outer overflows -> breaks and reads [B] even without any newline.
    assert_eq!(
        render(&build_program(false, "long_prefix"), "  ", 2, 6).unwrap(),
        "long_prefix[B]"
    );
}

#[test]
fn deeply_nested_adaptive_choices_stay_within_rollback_budget() {
    use super::pretty::engine::{DEFAULT_ROLLBACK_BUDGET, EngineOptions, render_with_options};
    use super::pretty::ir::{CallScope, Candidate, CandidateFit, LayoutProgram, Mode, Op};

    let mut program = LayoutProgram::new();
    let open = program.intern_str("(");
    let close = program.intern_str(")");
    let leaf = program.intern_str("x");

    let mut current = program.push_ops([Op::Text {
        text: leaf,
        width: 1,
        indent_at_line_start: true,
    }]);
    // Build 18 nested adaptive choices whose preferred branch always fails at
    // width 4 because of a trailing overflow marker on the outer level.
    for _ in 0..18 {
        let pref = program.push_ops([Op::Call {
            range: current,
            scope: CallScope::Plain,
        }]);
        let fb = program.push_ops([
            Op::Text {
                text: open,
                width: 1,
                indent_at_line_start: true,
            },
            Op::HardLine,
            Op::Call {
                range: current,
                scope: CallScope::Indented {
                    extra_base_indent: 1,
                    promote_continuation: false,
                },
            },
            Op::HardLine,
            Op::Text {
                text: close,
                width: 1,
                indent_at_line_start: true,
            },
        ]);
        let (cs, cl) = program
            .push_candidates(&[
                Candidate {
                    range: pref,
                    fit: CandidateFit::Adaptive {
                        initial_mode: Mode::Flat,
                    },
                },
                Candidate {
                    range: fb,
                    fit: CandidateFit::Fallback,
                },
            ])
            .unwrap();
        current = program.push_ops([Op::Choice { start: cs, len: cl }]);
    }
    let overflow = program.intern_str("overflow_tail");
    program.root = program.push_ops([
        Op::Call {
            range: current,
            scope: CallScope::Plain,
        },
        Op::Text {
            text: overflow,
            width: 13,
            indent_at_line_start: true,
        },
    ]);

    let (output, stats, _) =
        render_with_options(&program, "  ", 2, 4, EngineOptions::default()).unwrap();
    assert!(output.contains('x'));
    assert!(output.ends_with("overflow_tail"));
    assert!(stats.rollbacks <= DEFAULT_ROLLBACK_BUDGET);
    assert!(stats.executed_ops > 0);
}

#[test]
fn flat_candidate_checks_trailing_same_line_suffix_before_falling_back() {
    use super::pretty::engine::render;
    use super::pretty::ir::{Candidate, CandidateFit, LayoutProgram, Op};

    let mut program = LayoutProgram::new();
    let short = program.intern_str("flat_value");
    let open = program.intern_str("(");
    let indented = program.intern_str("  flat_value");
    let close = program.intern_str(")");
    let semi = program.intern_str(";");

    let c0 = program.push_ops([Op::Text {
        text: short,
        width: 10,
        indent_at_line_start: true,
    }]);
    let c1 = program.push_ops([
        Op::Text {
            text: open,
            width: 1,
            indent_at_line_start: true,
        },
        Op::HardLine,
        Op::Text {
            text: indented,
            width: 12,
            indent_at_line_start: true,
        },
        Op::HardLine,
        Op::Text {
            text: close,
            width: 1,
            indent_at_line_start: true,
        },
    ]);
    let (cs, cl) = program
        .push_candidates(&[
            Candidate {
                range: c0,
                fit: CandidateFit::Flat,
            },
            Candidate {
                range: c1,
                fit: CandidateFit::Fallback,
            },
        ])
        .unwrap();
    program.root = program.push_ops([
        Op::Choice { start: cs, len: cl },
        Op::Text {
            text: semi,
            width: 1,
            indent_at_line_start: true,
        },
    ]);

    assert_eq!(render(&program, "  ", 2, 11).unwrap(), "flat_value;");
    assert_eq!(
        render(&program, "  ", 2, 10).unwrap(),
        "(\n  flat_value\n);"
    );
}

#[test]
fn large_statement_blocks_render_and_drop_safely_on_2mib_thread() {
    let handle = std::thread::Builder::new()
        .stack_size(2 * 1024 * 1024)
        .spawn(|| {
            let mut all_wrap = CodeBlock::builder();
            for _ in 0..10_000 {
                all_wrap.add_statement("call(a,%Wb)", ());
            }
            let all_wrap = all_wrap.build().unwrap();
            let rendered_ts = render_block(&all_wrap, 80);
            assert_eq!(rendered_ts.lines().count(), 10_000);
            assert!(rendered_ts.starts_with("call(a, b);\n"));
            let rendered_rs = all_wrap
                .render_standalone(&crate::lang::rust::Rust::new(), 80)
                .unwrap();
            assert_eq!(rendered_rs.lines().count(), 10_000);
            assert!(rendered_rs.starts_with("call(a, b);\n"));
            drop(all_wrap);

            let mut single_wrap = CodeBlock::builder();
            single_wrap.add_statement("call(a,%Wb)", ());
            for _ in 1..20_000 {
                single_wrap.add_statement("call(a, b)", ());
            }
            let single_wrap = single_wrap.build().unwrap();
            let rendered_single_ts = render_block(&single_wrap, 80);
            assert_eq!(rendered_single_ts.lines().count(), 20_000);
            assert!(rendered_single_ts.starts_with("call(a, b);\n"));
            let rendered_single_rs = single_wrap
                .render_standalone(&crate::lang::rust::Rust::new(), 80)
                .unwrap();
            assert_eq!(rendered_single_rs.lines().count(), 20_000);
            assert!(rendered_single_rs.starts_with("call(a, b);\n"));
            drop(single_wrap);
        })
        .expect("spawn 2 MiB worker thread");
    handle
        .join()
        .expect("2 MiB worker thread must not overflow");
}

fn compile_pretty_program_with_inlining(
    lang: &dyn RendererLang,
    block: &CodeBlock,
    width: usize,
    enable_group_inlining: bool,
) -> super::pretty::ir::LayoutProgram {
    let imports = ImportGroup::new();
    let preparer = SourcePreparer::new(lang);
    let prepared = preparer
        .prepare_source_block(block, DiagnosticPath::root("test"))
        .unwrap();
    let renderer = CodeRenderer::new(lang, &imports, width);
    let mut adapter =
        PrettyAdapter::new(lang.indent_unit(), width).with_group_inlining(enable_group_inlining);
    adapter.begin_group(LayoutGroup::IndependentBreaks).unwrap();
    renderer
        .walk_nodes(&prepared.nodes, None, &mut adapter)
        .unwrap();
    adapter.end_group().unwrap();
    adapter.compile_program().unwrap()
}

#[test]
fn flat_conditional_indent_is_inert_around_expandable_child_group() {
    use super::pretty::engine::{EngineOptions, render_with_options};
    use super::pretty::ir::{CallScope, Candidate, CandidateFit, LayoutProgram, Mode, Op};

    let mut program = LayoutProgram::new();
    let child_id = program.reserve_group();
    let head = program.intern_str("head(");
    let a = program.intern_str("alpha");
    let b = program.intern_str("beta");
    let close = program.intern_str(")");
    let fb = program.intern_str("fallback");

    let child_body = program.push_ops([
        Op::Text {
            text: head,
            width: 5,
            indent_at_line_start: true,
        },
        Op::IndentDelta {
            delta: 1,
            conditional: true,
        },
        Op::SoftLine {
            flat_text: super::pretty::ir::StrSlice::EMPTY,
            flat_width: 0,
        },
        Op::Text {
            text: a,
            width: 5,
            indent_at_line_start: true,
        },
        Op::SoftLine {
            flat_text: super::pretty::ir::StrSlice::SPACE,
            flat_width: 1,
        },
        Op::Text {
            text: b,
            width: 4,
            indent_at_line_start: true,
        },
        Op::IndentDelta {
            delta: -1,
            conditional: true,
        },
        Op::SoftLine {
            flat_text: super::pretty::ir::StrSlice::EMPTY,
            flat_width: 0,
        },
        Op::Text {
            text: close,
            width: 1,
            indent_at_line_start: true,
        },
    ]);
    program.finalize_group(child_id, child_body, false);

    // Outer Adaptive candidate starts in (Mode::Flat, single_line: false) with
    // a direct conditional IndentDelta(+1) wrapping an expandable child group.
    // Because Mode::Flat treats conditional IndentDelta as a no-op, the child's
    // expanded lines must indent by 2 spaces (only the child's own +1), not 4.
    let cand0 = program.push_ops([
        Op::IndentDelta {
            delta: 1,
            conditional: true,
        },
        Op::Group {
            id: child_id,
            body: child_body,
            force_break: false,
        },
        Op::IndentDelta {
            delta: -1,
            conditional: true,
        },
    ]);
    let cand1 = program.push_ops([Op::Text {
        text: fb,
        width: 8,
        indent_at_line_start: true,
    }]);
    let (cs, cl) = program
        .push_candidates(&[
            Candidate {
                range: cand0,
                fit: CandidateFit::Adaptive {
                    initial_mode: Mode::Flat,
                },
            },
            Candidate {
                range: cand1,
                fit: CandidateFit::Fallback,
            },
        ])
        .unwrap();
    let choice_range = program.push_ops([Op::Choice { start: cs, len: cl }]);
    program.root = program.push_ops([Op::Call {
        range: choice_range,
        scope: CallScope::Plain,
    }]);

    let (rendered, _, _) =
        render_with_options(&program, "  ", 2, 10, EngineOptions::default()).unwrap();
    assert_eq!(rendered, "head(\n  alpha\n  beta\n)");
}

#[test]
fn forced_preferred_inner_runs_expanded_inside_flat_adaptive_parent() {
    let inner_forced = LayoutBlock::consistent(
        LayoutBreakMode::Space,
        "(",
        ")",
        "(",
        ")",
        vec![
            CodeNode::Literal("first".to_owned()),
            CodeNode::SoftBreak,
            CodeNode::Literal("second".to_owned()),
        ],
    )
    .with_preferred_inner_breaks()
    .with_force_break(true);
    let outer = LayoutBlock::consistent(
        LayoutBreakMode::Space,
        "x = ",
        "",
        "x = [",
        "]",
        vec![CodeNode::Layout(inner_forced)],
    )
    .with_preferred_inner_breaks();
    let block = CodeBlock {
        nodes: vec![CodeNode::Layout(outer)],
    };
    // The inner forced preferred layout enters Mode::Expanded even though the
    // outer adaptive candidate runs in (Mode::Flat, single_line: false).
    assert_eq!(render_block(&block, 80), "x = (\n  first\n  second\n)");
}

#[test]
fn two_field_budget_and_optimization_toggles_are_output_and_rollback_equivalent() {
    use super::pretty::engine::{EngineOptions, render_with_options};
    use crate::lang::python::Python;
    use crate::spec::field_spec::FieldSpec;
    use crate::spec::modifiers::TypeKind;
    use crate::spec::type_spec::TypeSpec;

    let lang = Python::new();
    let class = TypeSpec::builder("Model", TypeKind::Class)
        .add_field(
            FieldSpec::builder("other", TypeName::primitive("VeryLongAnnotatedTypeName"))
                .initializer(CodeBlock::of("make_value()", ()).unwrap())
                .build()
                .unwrap(),
        )
        .add_field(
            FieldSpec::builder("value", TypeName::primitive("VeryLongAnnotatedTypeName"))
                .initializer(CodeBlock::__sigil_layout_with_edges(
                    CodeBlock::of("first_arg,%Wsecond_arg,%Wthird_arg", ()).unwrap(),
                    true,
                    false,
                    true,
                    true,
                    "make_value(",
                    ")",
                    "make_value(",
                    ")",
                ))
                .build()
                .unwrap(),
        )
        .build()
        .unwrap();
    let blocks = class.emit(&lang).unwrap();
    let block = &blocks[0];

    for (budget, expected_rollbacks) in [(0, 0), (1, 1), (2, 1)] {
        let mut baseline: Option<String> = None;
        for enable_group_inlining in [false, true] {
            let program =
                compile_pretty_program_with_inlining(&lang, block, 50, enable_group_inlining);
            for enable_pruning in [false, true] {
                let (rendered, stats, _) = render_with_options(
                    &program,
                    lang.indent_unit(),
                    text_display_width(lang.indent_unit()),
                    50,
                    EngineOptions {
                        rollback_budget: budget,
                        enable_pruning,
                        trace_limit: 0,
                    },
                )
                .unwrap();
                assert_eq!(
                    stats.rollbacks, expected_rollbacks,
                    "budget={budget} inlining={enable_group_inlining} pruning={enable_pruning}"
                );
                if let Some(ref prev) = baseline {
                    assert_eq!(
                        &rendered, prev,
                        "mismatch for budget={budget} inlining={enable_group_inlining} pruning={enable_pruning}"
                    );
                } else {
                    baseline = Some(rendered);
                }
            }
        }
    }
}

#[test]
fn probe_remaining_width_keeps_pruning_and_inlining_error_equivalent_on_extreme_indent() {
    use super::pretty::engine::{EngineOptions, render_with_options};
    use super::pretty::ir::{LayoutProgram, Op, OpRange};

    // Simulate extreme indent_depth * indent_unit_width > usize::MAX on both
    // 32-bit and 64-bit targets by setting indent_unit_width = usize::MAX / 2 + 1
    // and indent_depth = 2.
    let huge_unit_width = usize::MAX / 2 + 1;

    // Case 1: flat_prefix = "x\n" (Impossible), broken_prefix = "", empty body.
    let mut program_a = LayoutProgram::new();
    let g = program_a.reserve_group();
    let x = program_a.intern_str("x");
    let flat_branch = program_a.push_ops([
        Op::Text {
            text: x,
            width: 1,
            indent_at_line_start: true,
        },
        Op::HardLine,
    ]);
    let body = program_a.push_ops([Op::IfBreak {
        group: g,
        broken: OpRange::EMPTY,
        flat: flat_branch,
    }]);
    program_a.finalize_group(g, body, false);
    program_a.root = program_a.push_ops([
        Op::IndentDelta {
            delta: 2,
            conditional: false,
        },
        Op::Group {
            id: g,
            body,
            force_break: false,
        },
    ]);

    let res_pruned = render_with_options(
        &program_a,
        " ",
        huge_unit_width,
        80,
        EngineOptions {
            enable_pruning: true,
            ..EngineOptions::default()
        },
    )
    .map(|(out, stats, _)| (out, stats.rollbacks));
    let res_unpruned = render_with_options(
        &program_a,
        " ",
        huge_unit_width,
        80,
        EngineOptions {
            enable_pruning: false,
            ..EngineOptions::default()
        },
    )
    .map(|(out, stats, _)| (out, stats.rollbacks));
    assert_eq!(res_pruned, Ok((String::new(), 0)));
    assert_eq!(res_pruned, res_unpruned);

    // Case 2: empty ordinary layout followed by Layout(flat="", broken="x") + HardLine.
    let build_case_b = |inline_empty: bool| {
        let mut prog = LayoutProgram::new();
        let g2 = prog.reserve_group();
        let x = prog.intern_str("x");
        let broken_x = prog.push_ops([Op::Text {
            text: x,
            width: 1,
            indent_at_line_start: true,
        }]);
        let g2_body = prog.push_ops([Op::IfBreak {
            group: g2,
            broken: broken_x,
            flat: OpRange::EMPTY,
        }]);
        prog.finalize_group(g2, g2_body, false);
        let mut root_ops = vec![Op::IndentDelta {
            delta: 2,
            conditional: false,
        }];
        if !inline_empty {
            let g1 = prog.reserve_group();
            prog.finalize_group(g1, OpRange::EMPTY, false);
            root_ops.push(Op::Group {
                id: g1,
                body: OpRange::EMPTY,
                force_break: false,
            });
        }
        root_ops.push(Op::Group {
            id: g2,
            body: g2_body,
            force_break: false,
        });
        root_ops.push(Op::HardLine);
        prog.root = prog.push_ops(root_ops);
        prog
    };

    let prog_inlined = build_case_b(true);
    let prog_wrapped = build_case_b(false);
    let out_inlined = render_with_options(
        &prog_inlined,
        " ",
        huge_unit_width,
        80,
        EngineOptions::default(),
    )
    .map(|(out, stats, _)| (out, stats.rollbacks));
    let out_wrapped = render_with_options(
        &prog_wrapped,
        " ",
        huge_unit_width,
        80,
        EngineOptions::default(),
    )
    .map(|(out, stats, _)| (out, stats.rollbacks));
    assert_eq!(out_inlined, Ok(("\n".to_owned(), 0)));
    assert_eq!(out_inlined, out_wrapped);
}

#[test]
fn dedent_first_sequence_and_overflowed_line_zero_width_semantics_match_probe() {
    use super::pretty::engine::{EngineOptions, render_with_options};

    // Dedent-first Sequence must never guess line-start indent in FlatSummary.
    let dedent_seq = CodeBlock {
        nodes: vec![
            CodeNode::Indent,
            CodeNode::Sequence(vec![
                CodeNode::Dedent,
                CodeNode::Literal("abcd".to_owned()),
                CodeNode::SoftBreak,
                CodeNode::Literal("ef".to_owned()),
            ]),
        ],
    };
    let lang = TypeScript::new();
    let prog = compile_pretty_program_with_inlining(&lang, &dedent_seq, 7, true);
    let (with_pruning, _, _) = render_with_options(
        &prog,
        "  ",
        2,
        7,
        EngineOptions {
            enable_pruning: true,
            ..EngineOptions::default()
        },
    )
    .unwrap();
    let (without_pruning, _, _) = render_with_options(
        &prog,
        "  ",
        2,
        7,
        EngineOptions {
            enable_pruning: false,
            ..EngineOptions::default()
        },
    )
    .unwrap();
    assert_eq!(with_pruning, "abcd ef");
    assert_eq!(with_pruning, without_pruning);

    // On an already-overflowed line (`xx` at width 1):
    // 1. Truly empty Layout(flat="", broken="()") stays Flat ("").
    let empty_after_overflow = CodeBlock {
        nodes: vec![
            CodeNode::Literal("xx".to_owned()),
            CodeNode::Layout(LayoutBlock::consistent(
                LayoutBreakMode::Empty,
                "",
                "",
                "(",
                ")",
                Vec::new(),
            )),
        ],
    };
    assert_eq!(render_block(&empty_after_overflow, 1), "xx");

    // 2. Non-empty zero-width text (WidthOpaque comment) fails flat probe on overflowed line.
    let opaque_lang = TestLang {
        opaque_comments: true,
        ..test_lang("  ")
    };
    let opaque_after_overflow = CodeBlock {
        nodes: vec![
            CodeNode::Literal("xx".to_owned()),
            CodeNode::Layout(LayoutBlock::consistent(
                LayoutBreakMode::Empty,
                "",
                "",
                "(",
                ")",
                vec![CodeNode::Comment("ok".to_owned())],
            )),
        ],
    };
    let imports = ImportGroup::new();
    let renderer = CodeRenderer::new(&opaque_lang, &imports, 1);
    assert_eq!(
        renderer.render(&opaque_after_overflow).unwrap(),
        "xx(// ok)"
    );

    // 3. Empty Adaptive candidate still rolls back to Fallback on already-overflowed line.
    let empty_adaptive = CodeBlock {
        nodes: vec![
            CodeNode::Literal("xx".to_owned()),
            CodeNode::Layout(
                LayoutBlock::consistent(LayoutBreakMode::Space, "", "", "(", ")", Vec::new())
                    .with_preferred_inner_breaks(),
            ),
        ],
    };
    assert_eq!(render_block(&empty_adaptive, 1), "xx(\n\n)");
}

#[test]
fn soft_line_captures_depth_while_hard_line_defers_base_indent_and_statement_begin_reuses_pending()
{
    // `%>ab%W%<cd` in default TypeScript (2-space indent) has flat width 7.
    let plain = CodeBlock::of("%>ab%W%<cd", ()).unwrap();
    assert_eq!(render_block(&plain, 7), "  ab cd");
    assert_eq!(render_block(&plain, 6), "  ab\n  cd");

    // `%>ab%W%<%[cd%]` in default TypeScript has flat width 8 (`  ab cd;`).
    let with_stmt_begin = CodeBlock::of("%>ab%W%<%[cd%]", ()).unwrap();
    assert_eq!(render_block(&with_stmt_begin, 8), "  ab cd;");
    assert_eq!(render_block(&with_stmt_begin, 7), "  ab\n  cd;");

    // Line-start flat space soft break materializes pending indent before `" "`.
    let leading_space = CodeBlock::of("%>%Wx%<", ()).unwrap();
    assert_eq!(render_block(&leading_space, 80), "   x");
    let leading_space_nl = CodeBlock::of("%>%W\n%<", ()).unwrap();
    assert_eq!(render_block(&leading_space_nl, 80), "   \n");
}

#[test]
fn orthogonal_mode_and_single_line_preserve_ancestor_commitment_across_forced_child() {
    use super::pretty::engine::{EngineOptions, render_with_options};
    use super::pretty::ir::{Candidate, CandidateFit, LayoutProgram, Mode, Op, StrSlice};

    // Outer(Flat) -> Forced(Expanded) -> Normal(a%Wb)
    // Forced child has no direct SoftLine/HardLine, so Outer fits flat and the
    // normal grandchild inherits single_line=true and stays flat ("a b").
    let mut prog = LayoutProgram::new();
    let outer_id = prog.reserve_group();
    let forced_id = prog.reserve_group();
    let normal_id = prog.reserve_group();
    let a = prog.intern_str("a");
    let b = prog.intern_str("b");
    let normal_body = prog.push_ops([
        Op::Text {
            text: a,
            width: 1,
            indent_at_line_start: true,
        },
        Op::SoftLine {
            flat_text: StrSlice::SPACE,
            flat_width: 1,
        },
        Op::Text {
            text: b,
            width: 1,
            indent_at_line_start: true,
        },
    ]);
    prog.finalize_group(normal_id, normal_body, false);
    let forced_body = prog.push_ops([Op::Group {
        id: normal_id,
        body: normal_body,
        force_break: false,
    }]);
    prog.finalize_group(forced_id, forced_body, true);
    let outer_body = prog.push_ops([Op::Group {
        id: forced_id,
        body: forced_body,
        force_break: true,
    }]);
    prog.finalize_group(outer_id, outer_body, false);
    prog.root = prog.push_ops([Op::Group {
        id: outer_id,
        body: outer_body,
        force_break: false,
    }]);

    let (rendered, _, _) =
        render_with_options(&prog, "  ", 2, 10, EngineOptions::default()).unwrap();
    assert_eq!(rendered, "a b");

    // Outer(Flat) -> Forced(Expanded) -> Choice(Adaptive("x"), Fallback("FALLBACK"))
    // With rollback_budget = 0, single_line=true must run candidate 0 directly
    // without checkpointing or falling back.
    let mut choice_prog = LayoutProgram::new();
    let outer_id = choice_prog.reserve_group();
    let forced_id = choice_prog.reserve_group();
    let x = choice_prog.intern_str("x");
    let fb = choice_prog.intern_str("FALLBACK");
    let c0 = choice_prog.push_ops([Op::Text {
        text: x,
        width: 1,
        indent_at_line_start: true,
    }]);
    let c1 = choice_prog.push_ops([Op::Text {
        text: fb,
        width: 8,
        indent_at_line_start: true,
    }]);
    let (cs, cl) = choice_prog
        .push_candidates(&[
            Candidate {
                range: c0,
                fit: CandidateFit::Adaptive {
                    initial_mode: Mode::Flat,
                },
            },
            Candidate {
                range: c1,
                fit: CandidateFit::Fallback,
            },
        ])
        .unwrap();
    let forced_body = choice_prog.push_ops([Op::Choice { start: cs, len: cl }]);
    choice_prog.finalize_group(forced_id, forced_body, true);
    let outer_body = choice_prog.push_ops([Op::Group {
        id: forced_id,
        body: forced_body,
        force_break: true,
    }]);
    choice_prog.finalize_group(outer_id, outer_body, false);
    choice_prog.root = choice_prog.push_ops([Op::Group {
        id: outer_id,
        body: outer_body,
        force_break: false,
    }]);

    let (rendered, stats, _) = render_with_options(
        &choice_prog,
        "  ",
        2,
        10,
        EngineOptions {
            rollback_budget: 0,
            enable_pruning: true,
            trace_limit: 0,
        },
    )
    .unwrap();
    assert_eq!(rendered, "x");
    assert_eq!(stats.adaptive_attempts, 0);
    assert_eq!(stats.budget_exhaustions, 0);
}

#[test]
fn indented_call_scope_delta_undo_preserves_cross_container_base_indent() {
    let wrapped_cross_container = CodeBlock {
        nodes: vec![
            CodeNode::Layout(
                LayoutBlock::consistent(
                    LayoutBreakMode::Space,
                    "",
                    "",
                    "(",
                    ")",
                    vec![CodeNode::Nested(CodeBlock {
                        nodes: vec![
                            CodeNode::Indent,
                            CodeNode::Literal("very_long_body_value".to_owned()),
                        ],
                    })],
                )
                .with_preferred_inner_breaks(),
            ),
            CodeNode::Newline,
            CodeNode::Literal("tail".to_owned()),
            CodeNode::Dedent,
        ],
    };
    // Narrow width forces the wrapped CallScope::Indented fallback branch:
    // inside the scope base_indent is 1 (wrapper) + 1 (Nested Indent) = 2 (4 spaces);
    // exiting the scope undoes only its local delta (+1) so `)` and `tail` stay at 1 (2 spaces).
    assert_eq!(
        render_block(&wrapped_cross_container, 8),
        "(\n    very_long_body_value\n  )\n  tail"
    );

    // Synthetic wrapper indent must never pay for a body's block-level DedentUnderflow.
    let mut adapter = PrettyAdapter::new("  ", 80);
    let preferred = LayoutBlock::consistent(LayoutBreakMode::Space, "", "", "(", ")", Vec::new())
        .with_preferred_inner_breaks();
    adapter.begin_layout(&preferred).unwrap();
    adapter.layout_edge(LayoutEdge::OpenIndent).unwrap();
    adapter.layout_edge(LayoutEdge::Open).unwrap();
    adapter.begin_group(LayoutGroup::IndependentBreaks).unwrap();
    assert_eq!(
        adapter.dedent(),
        Err(RenderError::DedentUnderflow {
            path: RenderPath::Pretty
        }
        .into())
    );
}

#[test]
fn group_inlining_excludes_call_and_respects_trailing_separator_boundaries() {
    // Nested wrapping a forced PreferInner must preserve expanded body semantics.
    let forced_inner = LayoutBlock::consistent(
        LayoutBreakMode::Space,
        "(",
        ")",
        "(",
        ")",
        vec![
            CodeNode::Literal("a".to_owned()),
            CodeNode::SoftBreak,
            CodeNode::Literal("b".to_owned()),
        ],
    )
    .with_preferred_inner_breaks()
    .with_force_break(true);
    let block = CodeBlock {
        nodes: vec![CodeNode::Nested(CodeBlock {
            nodes: vec![CodeNode::Layout(forced_inner)],
        })],
    };
    assert_eq!(render_block(&block, 80), "(\n  a\n  b\n)");

    // Empty Nested clears parent Layout's trailing break index.
    let cleared_by_empty_nested = CodeBlock {
        nodes: vec![CodeNode::Layout(
            LayoutBlock::consistent(
                LayoutBreakMode::Empty,
                "(",
                ")",
                "(",
                ")",
                vec![
                    CodeNode::Literal("very_long_item".to_owned()),
                    CodeNode::SoftBreak,
                    CodeNode::Nested(CodeBlock { nodes: Vec::new() }),
                ],
            )
            .with_trailing_comma(TrailingCommaPolicy::IfBroken),
        )],
    };
    assert_eq!(
        render_block(&cleared_by_empty_nested, 4),
        "(very_long_item\n,)"
    );

    // Nested trailing SoftBreak does not propagate to parent Layout trailing comma,
    // while lazy LineStart::SoftLine still preserves following sibling indentation.
    let nested_trailing_break_in_layout = CodeBlock {
        nodes: vec![CodeNode::Layout(
            LayoutBlock::consistent(
                LayoutBreakMode::Space,
                "(",
                ")",
                "(",
                ")",
                vec![CodeNode::Nested(CodeBlock {
                    nodes: vec![
                        CodeNode::Literal("very_long_item".to_owned()),
                        CodeNode::SoftBreak,
                    ],
                })],
            )
            .with_trailing_comma(TrailingCommaPolicy::IfBroken),
        )],
    };
    assert_eq!(
        render_block(&nested_trailing_break_in_layout, 4),
        "(very_long_item\n,)"
    );
}

#[test]
fn inner_adaptive_commit_preserves_outer_rollback_log_and_budget_only_skips_adaptive() {
    use super::pretty::engine::{EngineOptions, render_with_options};
    use super::pretty::ir::{CallScope, Candidate, CandidateFit, LayoutProgram, Mode, Op, OpRange};

    let mut prog = LayoutProgram::new();
    let inner_group = prog.reserve_group();
    let flat_tag = prog.intern_str("[F]");
    let broken_tag = prog.intern_str("[B]");
    let long_tail = prog.intern_str("_overflow_outer");
    let flat_alt = prog.intern_str("flat_alt");
    let fallback_txt = prog.intern_str("fb");

    let tag_flat_range = prog.push_ops([Op::Text {
        text: flat_tag,
        width: 3,
        indent_at_line_start: true,
    }]);
    let tag_broken_range = prog.push_ops([Op::Text {
        text: broken_tag,
        width: 3,
        indent_at_line_start: true,
    }]);
    let inner_group_body = prog.push_ops([Op::IfBreak {
        group: inner_group,
        broken: tag_broken_range,
        flat: tag_flat_range,
    }]);
    prog.finalize_group(inner_group, inner_group_body, false);

    // Inner Adaptive succeeds and commits inner_group = Flat.
    let inner_cand0 = prog.push_ops([Op::Group {
        id: inner_group,
        body: inner_group_body,
        force_break: false,
    }]);
    let inner_cand1 = prog.push_ops([Op::Text {
        text: fallback_txt,
        width: 2,
        indent_at_line_start: true,
    }]);
    let (ics, icl) = prog
        .push_candidates(&[
            Candidate {
                range: inner_cand0,
                fit: CandidateFit::Adaptive {
                    initial_mode: Mode::Flat,
                },
            },
            Candidate {
                range: inner_cand1,
                fit: CandidateFit::Fallback,
            },
        ])
        .unwrap();

    // Outer Choice:
    // 0: Adaptive(inner Choice + HardLine + long_tail)
    //    Because HardLine terminates inner's suffix probe on line 1, inner
    //    genuinely commits `inner_group = Flat` (`AdaptiveCommit(0)`), and ONLY
    //    afterward does `long_tail` overflow line 2 and roll back outer
    //    (`AdaptiveRollback(2)`), proving `group_mode_log` was NOT prematurely
    //    cleared on inner commit!
    // 1: Flat("flat_alt") -> even when rollback_budget == 0 skips Adaptive, Flat candidate STILL runs!
    // 2: Fallback("fb")
    let outer_cand0 = prog.push_ops([
        Op::Choice {
            start: ics,
            len: icl,
        },
        Op::HardLine,
        Op::Text {
            text: long_tail,
            width: 15,
            indent_at_line_start: true,
        },
    ]);
    let outer_cand1 = prog.push_ops([Op::Text {
        text: flat_alt,
        width: 8,
        indent_at_line_start: true,
    }]);
    let outer_cand2 = prog.push_ops([Op::Text {
        text: fallback_txt,
        width: 2,
        indent_at_line_start: true,
    }]);
    let (ocs, ocl) = prog
        .push_candidates(&[
            Candidate {
                range: outer_cand0,
                fit: CandidateFit::Adaptive {
                    initial_mode: Mode::Flat,
                },
            },
            Candidate {
                range: outer_cand1,
                fit: CandidateFit::Flat,
            },
            Candidate {
                range: outer_cand2,
                fit: CandidateFit::Fallback,
            },
        ])
        .unwrap();

    // After outer Choice finishes, reading inner_group via IfBreak must fail
    // with UndecidedGroup if outer_cand0 rolled back (proving group_mode_log
    // was NOT prematurely cleared when inner_cand0 committed!).
    let after_check = prog.push_ops([Op::IfBreak {
        group: inner_group,
        broken: OpRange::EMPTY,
        flat: OpRange::EMPTY,
    }]);
    let choice_range = prog.push_ops([Op::Choice {
        start: ocs,
        len: ocl,
    }]);
    prog.root = prog.push_ops([
        Op::Call {
            range: choice_range,
            scope: CallScope::Plain,
        },
        Op::Call {
            range: after_check,
            scope: CallScope::Plain,
        },
    ]);

    // With budget = 2, outer_cand0 enters, inner commits, outer overflows and
    // rolls back (restoring inner_group to None), outer_cand1 ("flat_alt") fits,
    // and trailing IfBreak(inner_group) observes UndecidedGroup!
    let err = render_with_options(
        &prog,
        "  ",
        2,
        10,
        EngineOptions {
            rollback_budget: 2,
            enable_pruning: true,
            trace_limit: 16,
        },
    )
    .unwrap_err();
    assert!(matches!(
        err.render(),
        Some(RenderError::InternalLayoutInvariant {
            violation: LayoutInvariantViolation::UndecidedGroup { group_id: 0, .. }
        })
    ));

    // Verify trace explicitly observes inner AdaptiveCommit(0) followed by
    // outer AdaptiveRollback(2), and budget = 0 skips Adaptive while still
    // selecting candidate 1 (`Flat("flat_alt")`) rather than jumping to Fallback.
    prog.root = prog.push_ops([Op::Choice {
        start: ocs,
        len: ocl,
    }]);
    let (out_b2, stats_b2, trace_b2) = render_with_options(
        &prog,
        "  ",
        2,
        10,
        EngineOptions {
            rollback_budget: 2,
            enable_pruning: true,
            trace_limit: 32,
        },
    )
    .unwrap();
    assert_eq!(out_b2, "flat_alt");
    assert_eq!(stats_b2.rollbacks, 1);
    let inner_commit_pos = trace_b2
        .iter()
        .position(|e| {
            matches!(
                e,
                super::pretty::engine::TraceEvent::AdaptiveCommit { candidate_index: 0 }
            )
        })
        .expect("inner adaptive must genuinely commit before outer rolls back");
    let outer_rollback_pos = trace_b2
        .iter()
        .position(|e| {
            matches!(
                e,
                super::pretty::engine::TraceEvent::AdaptiveRollback { candidate_index: 2 }
            )
        })
        .expect("outer adaptive must roll back on second line");
    assert!(
        inner_commit_pos < outer_rollback_pos,
        "expected inner commit before outer rollback, trace={trace_b2:?}"
    );

    let (out, stats, trace) = render_with_options(
        &prog,
        "  ",
        2,
        10,
        EngineOptions {
            rollback_budget: 0,
            enable_pruning: true,
            trace_limit: 16,
        },
    )
    .unwrap();
    assert_eq!(out, "flat_alt");
    assert_eq!(stats.rollbacks, 0);
    assert_eq!(stats.budget_exhaustions, 1);
    assert!(!trace.is_empty());
}

#[test]
fn inlineable_zero_width_containers_keep_pretty_probe_ops_linear() {
    use super::pretty::engine::{EngineOptions, render_with_options};

    let lang = TestLang {
        opaque_comments: true,
        ..test_lang("  ")
    };
    let count = 10_000usize;

    let build_and_check = |nodes: Vec<CodeNode>| {
        let mut all = nodes;
        // Force PrettyAdapter routing via trailing newline + soft break.
        all.push(CodeNode::Newline);
        all.push(CodeNode::SoftBreak);
        let block = CodeBlock { nodes: all };
        assert!(
            requires_pretty_adapter(&block.nodes),
            "stress input must route to PrettyAdapter"
        );
        let program = compile_pretty_program_with_inlining(&lang, &block, 80, true);
        let (_, stats, _) =
            render_with_options(&program, "  ", 2, 80, EngineOptions::default()).unwrap();
        assert!(
            stats.probe_ops < 100,
            "expected O(1) probe_ops after safe inlining, got {}",
            stats.probe_ops
        );
    };

    build_and_check(
        (0..count)
            .map(|_| CodeNode::Nested(CodeBlock { nodes: Vec::new() }))
            .collect(),
    );
    build_and_check(
        (0..count)
            .map(|_| {
                CodeNode::Nested(CodeBlock {
                    nodes: vec![CodeNode::StatementBegin],
                })
            })
            .collect(),
    );
    build_and_check(
        (0..count)
            .map(|_| {
                CodeNode::Nested(CodeBlock {
                    nodes: vec![CodeNode::Comment("opaque".to_owned())],
                })
            })
            .collect(),
    );
    build_and_check(
        (0..count)
            .map(|_| {
                CodeNode::Layout(LayoutBlock::consistent(
                    LayoutBreakMode::Space,
                    "",
                    "",
                    "",
                    "",
                    vec![CodeNode::Comment("opaque".to_owned())],
                ))
            })
            .collect(),
    );
}

#[test]
fn all_lines_validation_handles_shared_dags_forced_groups_and_call_cycles() {
    use super::pretty::ir::{CallScope, Candidate, CandidateFit, LayoutProgram, Op};

    // 1. Shared diamond DAG of depth 40 validates in linear time (would be 2^40 without dedup).
    let mut dag = LayoutProgram::new();
    let leaf_text = dag.intern_str("x");
    let mut current = dag.push_ops([Op::Text {
        text: leaf_text,
        width: 1,
        indent_at_line_start: true,
    }]);
    for _ in 0..40 {
        current = dag.push_ops([
            Op::Call {
                range: current,
                scope: CallScope::Plain,
            },
            Op::Call {
                range: current,
                scope: CallScope::Plain,
            },
        ]);
    }
    dag.push_candidates(&[
        Candidate {
            range: current,
            fit: CandidateFit::AllLines,
        },
        Candidate {
            range: current,
            fit: CandidateFit::Fallback,
        },
    ])
    .unwrap();

    // 2. Dynamic non-forced Group hidden inside a force_break: true Group is rejected.
    let mut nested_dyn = LayoutProgram::new();
    let inner_dyn = nested_dyn.reserve_group();
    let forced_outer = nested_dyn.reserve_group();
    let inner_body = nested_dyn.push_ops([Op::HardLine]);
    nested_dyn.finalize_group(inner_dyn, inner_body, false);
    let forced_body = nested_dyn.push_ops([Op::Group {
        id: inner_dyn,
        body: inner_body,
        force_break: false,
    }]);
    nested_dyn.finalize_group(forced_outer, forced_body, true);
    let cand_range = nested_dyn.push_ops([Op::Group {
        id: forced_outer,
        body: forced_body,
        force_break: true,
    }]);
    let err = nested_dyn
        .push_candidates(&[
            Candidate {
                range: cand_range,
                fit: CandidateFit::AllLines,
            },
            Candidate {
                range: inner_body,
                fit: CandidateFit::Fallback,
            },
        ])
        .unwrap_err();
    assert!(matches!(
        err.render(),
        Some(RenderError::InternalLayoutInvariant {
            violation: LayoutInvariantViolation::DynamicAllLinesCandidate {
                candidate_index: 0,
                ..
            }
        })
    ));

    // 3. Cyclic Op::Call graph (A -> B -> A) is rejected in AllLines, root, and Fallback.
    let mut cyclic = LayoutProgram::new();
    let (range_a, _) = cyclic.push_cyclic_call_pair_for_test();
    let err = cyclic
        .push_candidates(&[
            Candidate {
                range: range_a,
                fit: CandidateFit::AllLines,
            },
            Candidate {
                range: super::pretty::ir::OpRange::EMPTY,
                fit: CandidateFit::Fallback,
            },
        ])
        .unwrap_err();
    assert!(matches!(
        err.render(),
        Some(RenderError::InternalLayoutInvariant {
            violation: LayoutInvariantViolation::CyclicCallGraph { .. }
        })
    ));

    // Root-level cyclic Op::Call without AllLines is also rejected before execution.
    let mut cyclic_root = LayoutProgram::new();
    let (root_a, _) = cyclic_root.push_cyclic_call_pair_for_test();
    cyclic_root.root = root_a;
    let err = super::pretty::engine::render(&cyclic_root, "  ", 2, 80).unwrap_err();
    assert!(matches!(
        err.render(),
        Some(RenderError::InternalLayoutInvariant {
            violation: LayoutInvariantViolation::CyclicCallGraph { .. }
        })
    ));

    // Cyclic Op::Call inside a Fallback candidate is also rejected before execution.
    let mut cyclic_fallback = LayoutProgram::new();
    let (fb_a, _) = cyclic_fallback.push_cyclic_call_pair_for_test();
    let (cs, cl) = cyclic_fallback
        .push_candidates(&[Candidate {
            range: fb_a,
            fit: CandidateFit::Fallback,
        }])
        .unwrap();
    cyclic_fallback.root = cyclic_fallback.push_ops([Op::Choice { start: cs, len: cl }]);
    let err = super::pretty::engine::render(&cyclic_fallback, "  ", 2, 80).unwrap_err();
    assert!(matches!(
        err.render(),
        Some(RenderError::InternalLayoutInvariant {
            violation: LayoutInvariantViolation::CyclicCallGraph { .. }
        })
    ));
}

#[test]
fn probe_overlay_handles_ancestor_if_break_invalid_group_and_epoch_wraparound() {
    use super::pretty::engine::{render, render_with_initial_epoch_for_test};
    use super::pretty::ir::{GroupId, LayoutProgram, Mode, Op, OpRange, StrSlice};

    // Ancestor group being probed as Flat while child reads IfBreak(ancestor)
    // and breaks/stays flat correctly.
    let mut prog = LayoutProgram::new();
    let outer = prog.reserve_group();
    let inner = prog.reserve_group();
    let flat_s = prog.intern_str("F");
    let broken_s = prog.intern_str("BBBBBBBB");
    let f_range = prog.push_ops([Op::Text {
        text: flat_s,
        width: 1,
        indent_at_line_start: true,
    }]);
    let b_range = prog.push_ops([Op::Text {
        text: broken_s,
        width: 8,
        indent_at_line_start: true,
    }]);
    let inner_body = prog.push_ops([
        Op::IfBreak {
            group: outer,
            broken: b_range,
            flat: f_range,
        },
        Op::SoftLine {
            flat_text: StrSlice::SPACE,
            flat_width: 1,
        },
        Op::Text {
            text: flat_s,
            width: 1,
            indent_at_line_start: true,
        },
    ]);
    prog.finalize_group(inner, inner_body, false);
    let outer_body = prog.push_ops([Op::Group {
        id: inner,
        body: inner_body,
        force_break: false,
    }]);
    prog.finalize_group(outer, outer_body, false);
    prog.root = prog.push_ops([Op::Group {
        id: outer,
        body: outer_body,
        force_break: false,
    }]);

    assert_eq!(render(&prog, "  ", 2, 4).unwrap(), "F F");
    assert_eq!(render(&prog, "  ", 2, 2).unwrap(), "BBBBBBBB\nF");

    // Epoch wraparound from u64::MAX -> 1 MUST clear pre-seeded conflicting epoch-1
    // entries; otherwise g1's probe would read stale `Expanded` for g0 instead of
    // g0's decided `Flat` mode and wrongly expand g1.
    let mut wrap_prog = LayoutProgram::new();
    let g0 = wrap_prog.reserve_group();
    let g1 = wrap_prog.reserve_group();
    let ok = wrap_prog.intern_str("ok");
    let flat_mark = wrap_prog.intern_str("F");
    let broken_mark = wrap_prog.intern_str("BBBBBBBB");
    let g0_body = wrap_prog.push_ops([Op::Text {
        text: ok,
        width: 2,
        indent_at_line_start: true,
    }]);
    wrap_prog.finalize_group(g0, g0_body, false);
    let g1_flat = wrap_prog.push_ops([Op::Text {
        text: flat_mark,
        width: 1,
        indent_at_line_start: true,
    }]);
    let g1_broken = wrap_prog.push_ops([Op::Text {
        text: broken_mark,
        width: 8,
        indent_at_line_start: true,
    }]);
    let g1_body = wrap_prog.push_ops([
        Op::IfBreak {
            group: g0,
            broken: g1_broken,
            flat: g1_flat,
        },
        Op::SoftLine {
            flat_text: StrSlice::SPACE,
            flat_width: 1,
        },
        Op::Text {
            text: flat_mark,
            width: 1,
            indent_at_line_start: true,
        },
    ]);
    wrap_prog.finalize_group(g1, g1_body, false);
    wrap_prog.root = wrap_prog.push_ops([
        Op::Group {
            id: g0,
            body: g0_body,
            force_break: false,
        },
        Op::HardLine,
        Op::Group {
            id: g1,
            body: g1_body,
            force_break: false,
        },
    ]);
    // Pre-seed g0 with epoch 1 -> Expanded; g0 first runs at epoch u64::MAX - 1 -> u64::MAX
    // (deciding Flat), then g1 wraps u64::MAX -> 1 and must clear the stale (g0, 1, Expanded).
    let (wrapped_out, _) = render_with_initial_epoch_for_test(
        &wrap_prog,
        "  ",
        2,
        3,
        u64::MAX - 1,
        &[(g0, 1, Mode::Expanded)],
    )
    .unwrap();
    assert_eq!(wrapped_out, "ok\nF F");

    // Out-of-bounds GroupId in IfBreak fails closed with InvalidGroupId.
    let mut bad_group = LayoutProgram::new();
    bad_group.root = bad_group.push_ops([Op::IfBreak {
        group: GroupId(99),
        broken: OpRange::EMPTY,
        flat: OpRange::EMPTY,
    }]);
    let err = render(&bad_group, "  ", 2, 80).unwrap_err();
    assert_eq!(
        err.render(),
        Some(&RenderError::InternalLayoutInvariant {
            violation: LayoutInvariantViolation::InvalidGroupId {
                group_id: 99,
                group_count: 0,
            }
        })
    );

    // Undecided GroupId in IfBreak fails closed with UndecidedGroup.
    let mut undecided = LayoutProgram::new();
    let g = undecided.reserve_group();
    undecided.root = undecided.push_ops([Op::IfBreak {
        group: g,
        broken: OpRange::EMPTY,
        flat: OpRange::EMPTY,
    }]);
    let err = render(&undecided, "  ", 2, 80).unwrap_err();
    assert_eq!(
        err.render(),
        Some(&RenderError::InternalLayoutInvariant {
            violation: LayoutInvariantViolation::UndecidedGroup {
                group_id: 0,
                op_index: 0,
            }
        })
    );
}

#[test]
fn bypassed_preparation_layout_edges_fail_closed_on_both_direct_and_pretty() {
    use crate::error::PreferredEdgeSide;

    let ts = TypeScript::new();
    let imports = ImportGroup::new();
    let renderer = CodeRenderer::new(&ts, &imports, 80);

    // Malformed Coupled layout routed to BOTH DirectAdapter (no SoftBreak) and
    // PrettyAdapter (with SoftBreak), asserting exact RenderPath on each.
    for (bad_nodes, expected_path) in [
        (vec![], RenderPath::Direct),
        (vec![CodeNode::Indent], RenderPath::Direct),
        (vec![CodeNode::Indent, CodeNode::Dedent], RenderPath::Direct),
        (
            vec![
                CodeNode::Indent,
                CodeNode::Literal("x".to_owned()),
                CodeNode::Dedent,
            ],
            RenderPath::Direct,
        ),
        (
            vec![
                CodeNode::Literal("a".to_owned()),
                CodeNode::Literal("b".to_owned()),
                CodeNode::Literal("c".to_owned()),
                CodeNode::Literal("d".to_owned()),
            ],
            RenderPath::Direct,
        ),
        (vec![CodeNode::SoftBreak], RenderPath::Pretty),
        (
            vec![CodeNode::Indent, CodeNode::SoftBreak],
            RenderPath::Pretty,
        ),
        (
            vec![
                CodeNode::Indent,
                CodeNode::SoftBreak,
                CodeNode::Literal("x".to_owned()),
            ],
            RenderPath::Pretty,
        ),
        (
            vec![
                CodeNode::Literal("a".to_owned()),
                CodeNode::SoftBreak,
                CodeNode::Literal("c".to_owned()),
                CodeNode::Literal("d".to_owned()),
            ],
            RenderPath::Pretty,
        ),
    ] {
        let mut coupled =
            LayoutBlock::consistent(LayoutBreakMode::Space, "", "", "", "", Vec::new())
                .with_coupled_edges();
        *coupled.nodes_mut() = bad_nodes.clone();
        let block = CodeBlock {
            nodes: vec![CodeNode::Layout(coupled)],
        };
        assert_eq!(
            requires_pretty_adapter(&block.nodes),
            expected_path == RenderPath::Pretty
        );
        let err = renderer.render_prepared(&block).unwrap_err();
        assert_eq!(
            err.render(),
            Some(&RenderError::InternalLayoutInvariant {
                violation: LayoutInvariantViolation::MalformedCoupledEdges {
                    path: expected_path,
                }
            })
        );

        let mut preferred =
            LayoutBlock::consistent(LayoutBreakMode::Space, "", "", "", "", Vec::new())
                .with_preferred_inner_breaks();
        *preferred.nodes_mut() = bad_nodes;
        let pblock = CodeBlock {
            nodes: vec![CodeNode::Layout(preferred)],
        };
        let err = renderer.render_prepared(&pblock).unwrap_err();
        assert_eq!(err.render(), Some(&RenderError::IncompletePreferredEdges));
    }

    // DirectAdapter rejects duplicate/out-of-order edge events and incomplete coupled layout.
    let coupled = LayoutBlock::consistent(LayoutBreakMode::Space, "", "", "", "", Vec::new())
        .with_coupled_edges();
    let mut direct = DirectAdapter::new("  ", 80);
    direct.begin_layout(&coupled).unwrap();
    assert_eq!(
        direct.layout_edge(LayoutEdge::Open),
        Err(RenderError::InternalLayoutInvariant {
            violation: LayoutInvariantViolation::MalformedCoupledEdges {
                path: RenderPath::Direct,
            }
        }
        .into())
    );
    direct.layout_edge(LayoutEdge::OpenIndent).unwrap();
    assert_eq!(
        direct.layout_edge(LayoutEdge::OpenIndent),
        Err(RenderError::InternalLayoutInvariant {
            violation: LayoutInvariantViolation::MalformedCoupledEdges {
                path: RenderPath::Direct,
            }
        }
        .into())
    );
    assert_eq!(
        direct.end_layout(&coupled),
        Err(RenderError::InternalLayoutInvariant {
            violation: LayoutInvariantViolation::MalformedCoupledEdges {
                path: RenderPath::Direct,
            }
        }
        .into())
    );

    // PrettyAdapter detects SourceOutsidePreferredEdges on both BeforeOpen and AfterClose.
    let preferred = LayoutBlock::consistent(LayoutBreakMode::Space, "", "", "(", ")", Vec::new())
        .with_preferred_inner_breaks();
    let mut before_open = PrettyAdapter::new("  ", 80);
    before_open.begin_layout(&preferred).unwrap();
    before_open.layout_edge(LayoutEdge::OpenIndent).unwrap();
    before_open.raw_text("LOST").unwrap();
    assert_eq!(
        before_open.layout_edge(LayoutEdge::Open),
        Err(RenderError::InternalLayoutInvariant {
            violation: LayoutInvariantViolation::SourceOutsidePreferredEdges {
                op_index: 0,
                side: PreferredEdgeSide::BeforeOpen,
            }
        }
        .into())
    );

    let mut after_close = PrettyAdapter::new("  ", 80);
    after_close.begin_layout(&preferred).unwrap();
    after_close.layout_edge(LayoutEdge::OpenIndent).unwrap();
    after_close.layout_edge(LayoutEdge::Open).unwrap();
    after_close.raw_text("ok").unwrap();
    after_close.layout_edge(LayoutEdge::CloseDedent).unwrap();
    after_close.layout_edge(LayoutEdge::Close).unwrap();
    after_close.raw_text("TAIL").unwrap();
    assert_eq!(
        after_close.end_layout(&preferred),
        Err(RenderError::InternalLayoutInvariant {
            violation: LayoutInvariantViolation::SourceOutsidePreferredEdges {
                op_index: 1,
                side: PreferredEdgeSide::AfterClose,
            }
        }
        .into())
    );
}

#[test]
fn direct_and_pretty_enforce_capacity_overflow_and_per_unit_indent_width() {
    use crate::error::RenderCapacityOverflow;

    // DirectAdapter ColumnWidth overflow on raw_text.
    let mut direct_col = DirectAdapter::new("  ", 80);
    direct_col.set_column_for_test(usize::MAX);
    assert_eq!(
        direct_col.raw_text("a"),
        Err(RenderError::OutputCapacityOverflow {
            path: RenderPath::Direct,
            kind: RenderCapacityOverflow::ColumnWidth,
        }
        .into())
    );

    // DirectAdapter ColumnWidth overflow on indent_depth * indent_unit_width.
    let mut direct_indent_w = DirectAdapter::new("  ", 80);
    direct_indent_w.set_indent_depth_for_test(usize::MAX);
    assert_eq!(
        direct_indent_w.ensure_indent(),
        Err(RenderError::OutputCapacityOverflow {
            path: RenderPath::Direct,
            kind: RenderCapacityOverflow::ColumnWidth,
        }
        .into())
    );

    // DirectAdapter IndentBytes overflow when indent_unit_width == 0 but byte length > 1.
    let mut direct_indent_bytes = DirectAdapter::new("\u{200b}", 80);
    direct_indent_bytes.set_indent_depth_for_test(usize::MAX);
    assert_eq!(
        direct_indent_bytes.ensure_indent(),
        Err(RenderError::OutputCapacityOverflow {
            path: RenderPath::Direct,
            kind: RenderCapacityOverflow::IndentBytes,
        }
        .into())
    );

    // PrettyAdapter IndentBytes overflow on actual render().
    let mut pretty_prog = super::pretty::ir::LayoutProgram::new();
    let x = pretty_prog.intern_str("x");
    pretty_prog.root = pretty_prog.push_ops([
        super::pretty::ir::Op::IndentDelta {
            delta: isize::MAX,
            conditional: false,
        },
        super::pretty::ir::Op::Text {
            text: x,
            width: 1,
            indent_at_line_start: true,
        },
    ]);
    assert_eq!(
        super::pretty::engine::render(&pretty_prog, "\u{200b}", 0, 80),
        Err(RenderError::OutputCapacityOverflow {
            path: RenderPath::Pretty,
            kind: RenderCapacityOverflow::IndentBytes,
        }
        .into())
    );

    // Per-unit indent width matches across Direct and Pretty even for 2-level
    // Lam-Alef strings where concatenating two units would otherwise merge
    // `\u{0644}\u{0627}` (width 3 for repeated string vs 2 * 2 = 4 per-unit).
    let lam_alef_unit = "\u{0627}\u{0644}";
    let unit_w = text_display_width(lam_alef_unit);
    assert_eq!(unit_w, 2);
    assert_eq!(
        unicode_width::UnicodeWidthStr::width("\u{0627}\u{0644}\u{0627}\u{0644}"),
        3
    );
    let mut direct_lam = DirectAdapter::new(lam_alef_unit, 80);
    direct_lam.indent().unwrap();
    direct_lam.indent().unwrap();
    direct_lam.ensure_indent().unwrap();
    assert_eq!(direct_lam.current_column_for_test(), 2 * unit_w);

    let lang = test_lang(lam_alef_unit);
    let imports = ImportGroup::new();
    let block = CodeBlock::of("%>%>a%Wb%<%<", ()).unwrap();
    // 2 units * 2 = 4 columns + "a b" (3) = 7 columns (would be 6 if repeated-measured).
    let renderer_fit = CodeRenderer::new(&lang, &imports, 2 * unit_w + 3);
    assert_eq!(
        renderer_fit.render(&block).unwrap(),
        format!("{lam_alef_unit}{lam_alef_unit}a b")
    );
    let renderer_wrap = CodeRenderer::new(&lang, &imports, 2 * unit_w + 2);
    assert_eq!(
        renderer_wrap.render(&block).unwrap(),
        format!("{lam_alef_unit}{lam_alef_unit}a\n{lam_alef_unit}{lam_alef_unit}b")
    );

    // DirectAdapter honors WidthOpaque comments (zero column width) and
    // materializes line-start indent before a flat space soft break.
    let mut direct_parity = DirectAdapter::new("  ", 80);
    direct_parity.indent().unwrap();
    direct_parity.soft_break().unwrap();
    direct_parity
        .comment_text("# type: ignore", CommentLayout::WidthOpaque)
        .unwrap();
    assert_eq!(direct_parity.current_column_for_test(), 3);
    assert_eq!(direct_parity.finish().unwrap(), "   # type: ignore");
}

#[test]
fn indent_unit_is_read_once_and_trailing_separator_placement_covers_all_break_shapes() {
    use std::cell::Cell;

    // Stateful RendererLang returning valid indent on call 1 and "\n" on call 2:
    // render_prepared must read and validate indent_unit() once without TOCTOU.
    #[derive(Debug)]
    struct FlippingIndentLang {
        calls: Cell<usize>,
    }

    impl RendererLang for FlippingIndentLang {
        fn file_extension(&self) -> &str {
            "flip"
        }

        fn line_comment_prefix(&self) -> &str {
            "//"
        }

        fn indent_unit(&self) -> &str {
            let n = self.calls.get();
            self.calls.set(n + 1);
            if n == 0 { "  " } else { "\n" }
        }
    }

    let flip_lang = FlippingIndentLang {
        calls: Cell::new(0),
    };
    let imports = ImportGroup::new();
    let block = CodeBlock::of("%>ok%<", ()).unwrap();
    let rendered = CodeRenderer::new(&flip_lang, &imports, 80)
        .render(&block)
        .unwrap();
    assert_eq!(rendered, "  ok");
    assert_eq!(flip_lang.calls.get(), 1);

    // 1. Direct SoftBreak -> Dedent places trailing separator BEFORE the SoftBreak
    // (and SoftBreak captures continuation depth 1 before Dedent runs).
    let soft_then_dedent = CodeBlock {
        nodes: vec![CodeNode::Layout(
            LayoutBlock::consistent(
                LayoutBreakMode::Empty,
                "(",
                ")",
                "(",
                ")",
                vec![
                    CodeNode::Indent,
                    CodeNode::SoftBreak,
                    CodeNode::Literal("item".to_owned()),
                    CodeNode::SoftBreak,
                    CodeNode::Dedent,
                ],
            )
            .with_trailing_comma(TrailingCommaPolicy::Always),
        )],
    };
    assert_eq!(render_block(&soft_then_dedent, 80), "(\n  item,\n  )");

    // 2. Direct Dedent -> SoftBreak places trailing separator BEFORE the SoftBreak.
    let dedent_then_soft = CodeBlock {
        nodes: vec![CodeNode::Layout(
            LayoutBlock::consistent(
                LayoutBreakMode::Empty,
                "(",
                ")",
                "(",
                ")",
                vec![
                    CodeNode::Indent,
                    CodeNode::SoftBreak,
                    CodeNode::Literal("item".to_owned()),
                    CodeNode::Dedent,
                    CodeNode::SoftBreak,
                ],
            )
            .with_trailing_comma(TrailingCommaPolicy::Always),
        )],
    };
    assert_eq!(render_block(&dedent_then_soft, 80), "(\n  item,\n)");

    // 3. Empty Coupled layout with Always trailing separator places separator cleanly.
    let empty_coupled = CodeBlock {
        nodes: vec![CodeNode::Layout(
            LayoutBlock::consistent(LayoutBreakMode::Space, "{ ", " }", "{", "}", Vec::new())
                .with_coupled_edges()
                .with_trailing_separator(TrailingCommaPolicy::Always, ";"),
        )],
    };
    assert_eq!(render_block(&empty_coupled, 80), "{\n  ;\n}");

    // 4. Multiline trailing separator splits lines cleanly across broken layout.
    let multiline_sep = CodeBlock {
        nodes: vec![CodeNode::Layout(
            LayoutBlock::consistent(
                LayoutBreakMode::Space,
                "(",
                ")",
                "(",
                ")",
                vec![CodeNode::Literal("item".to_owned())],
            )
            .with_trailing_separator(TrailingCommaPolicy::Always, ",\n// end"),
        )],
    };
    assert_eq!(render_block(&multiline_sep, 80), "(item,\n// end)");

    // 5. PreferInner wrapped fallback splits body at last_trailing_break_index
    // so the separator precedes the trailing soft break rather than landing after it.
    let preferred_trailing = CodeBlock {
        nodes: vec![CodeNode::Layout(
            LayoutBlock::consistent(
                LayoutBreakMode::Space,
                "",
                "",
                "(",
                ")",
                vec![CodeNode::Literal("x".to_owned()), CodeNode::SoftBreak],
            )
            .with_preferred_inner_breaks()
            .with_trailing_comma(TrailingCommaPolicy::IfBroken)
            .with_force_break(true),
        )],
    };
    assert_eq!(render_block(&preferred_trailing, 80), "(\n  x,\n\n)");
}

#[test]
fn preparation_validates_malformed_layout_edges_across_typename_and_float_lowerers() {
    #[derive(Debug)]
    struct MalformedLowererLang {
        bad_type: bool,
        bad_float: bool,
        type_before_layout: bool,
    }

    impl RendererLang for MalformedLowererLang {
        fn file_extension(&self) -> &str {
            "bad"
        }

        fn line_comment_prefix(&self) -> &str {
            "//"
        }

        fn lower_type_name(&self, _type_name: &TypeName) -> Result<CodeBlock, SigilStitchError> {
            if !self.bad_type {
                return Ok(CodeBlock::of("int", ()).unwrap());
            }
            let layout = LayoutBlock::consistent(
                LayoutBreakMode::Space,
                "",
                "",
                "(",
                ")",
                vec![
                    CodeNode::Dedent,
                    CodeNode::Literal("x".to_owned()),
                    CodeNode::Indent,
                ],
            )
            .with_preferred_inner_breaks();
            if self.type_before_layout {
                // Earlier invalid primitive TypeRef must still take precedence.
                return Ok(CodeBlock {
                    nodes: vec![
                        CodeNode::TypeRef(TypeName::primitive(" ")),
                        CodeNode::Layout(layout),
                    ],
                });
            }
            Ok(CodeBlock {
                nodes: vec![CodeNode::Layout(layout)],
            })
        }

        fn lower_float_value(&self, _value: &FloatValue) -> Result<CodeBlock, SigilStitchError> {
            if !self.bad_float {
                return Ok(CodeBlock::of("1.0", ()).unwrap());
            }
            let mut layout = LayoutBlock::consistent(
                LayoutBreakMode::Space,
                "",
                "",
                "(",
                ")",
                vec![CodeNode::Literal("1.0".to_owned())],
            )
            .with_preferred_inner_breaks();
            // Inject source before opening edge while preserving indent balance.
            layout
                .nodes_mut()
                .insert(0, CodeNode::Literal("LOST".to_owned()));
            Ok(CodeBlock {
                nodes: vec![CodeNode::Layout(layout)],
            })
        }
    }

    let imports = ImportGroup::new();

    // 1. TypeName lowerer returning [Indent, SoftBreak, Dedent, "x", Indent, Dedent, SoftBreak].
    let bad_type_lang = MalformedLowererLang {
        bad_type: true,
        bad_float: false,
        type_before_layout: false,
    };
    let type_block = CodeBlock::of("%T", (TypeName::primitive("T"),)).unwrap();
    let err = CodeRenderer::new(&bad_type_lang, &imports, 80)
        .render(&type_block)
        .unwrap_err();
    assert!(matches!(
        err.source_preparation(),
        Some(SourcePreparationError::InvalidTypeNameStructure {
            language,
            context,
            violation: StructureViolation::MalformedLayoutEdges,
        }) if language == "bad" && context.ends_with(".node[0]")
    ));

    // 2. Earlier invalid TypeRef still takes precedence over later MalformedLayoutEdges.
    let precedence_lang = MalformedLowererLang {
        bad_type: true,
        bad_float: false,
        type_before_layout: true,
    };
    let err = CodeRenderer::new(&precedence_lang, &imports, 80)
        .render(&type_block)
        .unwrap_err();
    assert!(matches!(
        err.source_preparation(),
        Some(SourcePreparationError::InvalidTypeName { .. })
    ));

    // 3. FloatValue lowerer returning malformed preferred edges preserves exact FloatValue bits.
    let bad_float_lang = MalformedLowererLang {
        bad_type: false,
        bad_float: true,
        type_before_layout: false,
    };
    let fv = FloatValue::from_f32(-0.0);
    let float_block = CodeBlock::of("%L", (fv,)).unwrap();
    let err = CodeRenderer::new(&bad_float_lang, &imports, 80)
        .render(&float_block)
        .unwrap_err();
    assert_eq!(
        err.source_preparation(),
        Some(&SourcePreparationError::InvalidFloatValueStructure {
            language: "bad".to_owned(),
            value: fv,
            violation: StructureViolation::MalformedLayoutEdges,
        })
    );
}

#[test]
fn import_alias_expansion_flips_layout_width_boundary_including_go_qualification() {
    use crate::lang::go::Go;

    // Two colliding `User` imports in Go expand to package-qualified names
    // (e.g. `alpha.User` and `beta.User`), changing rendered width vs unqualified `User`.
    let a = TypeName::importable("example.com/alpha", "User");
    let b = TypeName::importable("example.com/beta", "User");
    let block = CodeBlock::of("var pair = []any{%T,%W%T}", (a, b)).unwrap();
    let file = FileSpec::builder_with("pair.go", Go::new())
        .add_code(block)
        .build()
        .unwrap();
    // Single line: `var pair = []any{alpha.User, BetaUser.User}` has length 43.
    let wide = file.render(43).unwrap();
    assert!(
        wide.contains("var pair = []any{alpha.User, BetaUser.User}\n"),
        "{wide}"
    );
    let narrow = file.render(42).unwrap();
    assert!(
        narrow.contains("var pair = []any{alpha.User,\nBetaUser.User}\n"),
        "{narrow}"
    );
    // Import header aliases remain identical across render widths.
    let wide_imports: Vec<_> = wide.lines().take(5).collect();
    let narrow_imports: Vec<_> = narrow.lines().take(5).collect();
    assert_eq!(wide_imports, narrow_imports);
}
