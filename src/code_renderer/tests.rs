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
    preferred_overflow.indent().unwrap();
    preferred_overflow.layout_edge(LayoutEdge::Open).unwrap();
    preferred_overflow.hard_break().unwrap();
    preferred_overflow.dedent().unwrap();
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
        "\n    very_long_value\n  "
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
        "\n\n    item\n  "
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
