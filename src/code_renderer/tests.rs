use super::*;
use super::{direct::DirectAdapter, layout::LayoutAdapter};

use crate::code_block::{CodeBlock, CommentArg, StringLitArg, VerbatimStrArg};
use crate::code_node::{BlockIntent, LayoutBlock, LayoutBreakMode, LayoutGroupMode};
use crate::error::{LayoutInvariantViolation, SourcePreparationError, StructureViolation};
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
fn layout_path_preserves_exact_tab_indentation() {
    let block = CodeBlock::of("list(%>%Walpha,%Wbeta%<%W)", ()).unwrap();
    let lang = test_lang("\t");
    let imports = ImportGroup::new();
    let renderer = CodeRenderer::new(&lang, &imports, 8);

    let output = renderer.render(&block).unwrap();
    assert_eq!(output, "list(\n\talpha,\n\tbeta )");
    assert!(!output.contains("\n "));
}

#[test]
fn layout_path_preserves_exact_multi_character_indentation() {
    let block = CodeBlock::of("list(%>%Walpha,%Wbeta%<%W)", ()).unwrap();
    let lang = test_lang(".-");
    let imports = ImportGroup::new();
    let renderer = CodeRenderer::new(&lang, &imports, 8);

    let output = renderer.render(&block).unwrap();
    assert_eq!(output, "list(\n.-alpha,\n.-beta )");
    assert!(!output.contains("\n  "));
}

#[test]
fn layout_path_reindents_multiline_structured_text() {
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

    let layout =
        CodeBlock::of("x(%>%W%S%<)", (StringLitArg("first\nsecond".to_string()),)).unwrap();
    assert_eq!(renderer.render(&layout).unwrap(), "x( first\nsecond)");

    let direct = CodeBlock::of(
        "%>value: %V%<",
        (VerbatimStrArg("first\nsecond".to_string()),),
    )
    .unwrap();
    assert_eq!(renderer.render(&direct).unwrap(), "  value: first\nsecond");

    let layout = CodeBlock::of(
        "x(%>%W%V%<)",
        (VerbatimStrArg("first\nsecond".to_string()),),
    )
    .unwrap();
    assert_eq!(renderer.render(&layout).unwrap(), "x( first\nsecond)");

    let whitespace_lines = "first\n   \n\t\nsecond";
    let layout = CodeBlock::of("%S%Wtail", (StringLitArg(whitespace_lines.to_string()),)).unwrap();
    assert_eq!(
        renderer.render(&layout).unwrap(),
        "first\n   \n\t\nsecond tail"
    );

    let layout =
        CodeBlock::of("%V%Wtail", (VerbatimStrArg(whitespace_lines.to_string()),)).unwrap();
    assert_eq!(
        renderer.render(&layout).unwrap(),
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
fn nested_and_sequence_soft_breaks_select_the_layout_adapter() {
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
fn sequence_soft_break_alone_selects_the_layout_adapter() {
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
    for (prefix, path) in [("", RenderPath::Direct), ("%W", RenderPath::Layout)] {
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
fn layout_adapter_reports_invalid_internal_operations() {
    let mut adapter = LayoutAdapter::new("  ", 80);
    assert_eq!(
        adapter.dedent(),
        Err(RenderError::DedentUnderflow {
            path: RenderPath::Layout
        }
        .into())
    );
    assert_eq!(
        adapter.end_group(),
        Err(RenderError::UnmatchedGroupEnd {
            path: RenderPath::Layout
        }
        .into())
    );
    let layout = LayoutBlock::consistent(LayoutBreakMode::Space, "", "", "", "", Vec::new());
    assert_eq!(
        adapter.end_layout(&layout),
        Err(RenderError::UnmatchedLayoutEnd {
            path: RenderPath::Layout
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
    let mut independent_adapter = LayoutAdapter::new("  ", 80);
    independent_adapter.begin_layout(&independent).unwrap();
    independent_adapter.soft_break().unwrap();
    independent_adapter.end_layout(&independent).unwrap();

    adapter.begin_group(LayoutGroup::IndependentBreaks).unwrap();
    assert_eq!(
        adapter.finish(),
        Err(RenderError::UnclosedGroup {
            path: RenderPath::Layout
        }
        .into())
    );
}

#[test]
fn layout_adapter_rejects_unbalanced_layout_scopes() {
    let layout = LayoutBlock::consistent(LayoutBreakMode::Space, "", "", "", "", Vec::new());

    let mut underflow = LayoutAdapter::new("  ", 80);
    underflow.begin_layout(&layout).unwrap();
    assert_eq!(
        underflow.dedent(),
        Err(RenderError::LayoutDedentUnderflow {
            path: RenderPath::Layout
        }
        .into())
    );

    let mut unbalanced = LayoutAdapter::new("  ", 80);
    unbalanced.begin_layout(&layout).unwrap();
    unbalanced.indent().unwrap();
    let mut global_overflow = LayoutAdapter::new("  ", 80);
    global_overflow.set_indent_depth_for_test(usize::MAX);
    assert_eq!(
        global_overflow.indent(),
        Err(RenderError::IndentOverflow {
            path: RenderPath::Layout
        }
        .into())
    );

    let mut layout_overflow = LayoutAdapter::new("  ", 80);
    layout_overflow.begin_layout(&layout).unwrap();
    layout_overflow.set_layout_indent_for_test(usize::MAX);
    assert_eq!(
        layout_overflow.indent(),
        Err(RenderError::LayoutIndentOverflow {
            path: RenderPath::Layout
        }
        .into())
    );

    let mut continuation_overflow = LayoutAdapter::new("  ", 80);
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
            path: RenderPath::Layout
        }
        .into())
    );

    let preferred_comma_layout =
        LayoutBlock::consistent(LayoutBreakMode::Space, "", "", "(", ")", Vec::new())
            .with_trailing_comma(TrailingCommaPolicy::IfBroken)
            .with_preferred_inner_breaks();
    let mut preferred_overflow = LayoutAdapter::new("  ", 80);
    preferred_overflow
        .begin_layout(&preferred_comma_layout)
        .unwrap();
    preferred_overflow.hard_break().unwrap();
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
        let layout = CodeBlock::of("marker%W\n%>value: %T%<", (compound_type,)).unwrap();

        for block in [&direct, &layout] {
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
        "type Value = Alpha\n  | Beta\n  | Gamma"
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
        CodeBlock::of("fail%Wlayout", ()).unwrap(),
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
fn layout_indentation_matches_across_direct_and_layout_adapters() {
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
    let layout = render_block(
        &CodeBlock::of("%L%Wtail", (layout_with_nested,)).unwrap(),
        80,
    );
    assert_eq!(direct, "(inner\n  line\n  seq)");
    assert_eq!(layout, "(inner\n  line\n  seq) tail");
}

#[test]
fn layout_with_broken_alternatives_without_soft_break_selects_layout_adapter() {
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
fn layout_adapter_rejects_mismatched_group_and_layout_ends() {
    let layout = LayoutBlock::consistent(LayoutBreakMode::Space, "", "", "", "", Vec::new());

    let mut group_as_layout = LayoutAdapter::new("  ", 80);
    group_as_layout
        .begin_group(LayoutGroup::IndependentBreaks)
        .unwrap();
    assert_eq!(
        group_as_layout.end_layout(&layout),
        Err(RenderError::UnmatchedLayoutEnd {
            path: RenderPath::Layout
        }
        .into())
    );

    let mut layout_as_group = LayoutAdapter::new("  ", 80);
    layout_as_group.begin_layout(&layout).unwrap();
    assert_eq!(
        layout_as_group.end_group(),
        Err(RenderError::UnmatchedGroupEnd {
            path: RenderPath::Layout
        }
        .into())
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
    without_separator["nodes"][0]["Layout"]["recipe"]["Group"]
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
    use super::layout::engine::render;
    use super::layout::ir::{Candidate, CandidateFit, LayoutProgram, Op};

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
    use super::layout::engine::render;
    use super::layout::ir::{LayoutProgram, Op, OpRange};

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
    use super::layout::engine::{DEFAULT_ROLLBACK_BUDGET, EngineOptions, render_with_options};
    use super::layout::ir::{CallScope, Candidate, CandidateFit, LayoutProgram, Mode, Op};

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
    use super::layout::engine::render;
    use super::layout::ir::{Candidate, CandidateFit, LayoutProgram, Op};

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

fn compile_layout_program_with_inlining(
    lang: &dyn RendererLang,
    block: &CodeBlock,
    width: usize,
    enable_group_inlining: bool,
) -> super::layout::ir::LayoutProgram {
    let imports = ImportGroup::new();
    let preparer = SourcePreparer::new(lang);
    let prepared = preparer
        .prepare_source_block(block, DiagnosticPath::root("test"))
        .unwrap();
    let renderer = CodeRenderer::new(lang, &imports, width);
    let mut adapter =
        LayoutAdapter::new(lang.indent_unit(), width).with_group_inlining(enable_group_inlining);
    adapter.begin_group(LayoutGroup::IndependentBreaks).unwrap();
    renderer.walk_nodes(&prepared.nodes, &mut adapter).unwrap();
    adapter.end_group().unwrap();
    adapter.compile_program().unwrap()
}

#[test]
fn flat_conditional_indent_is_inert_around_expandable_child_group() {
    use super::layout::engine::{EngineOptions, render_with_options};
    use super::layout::ir::{CallScope, Candidate, CandidateFit, LayoutProgram, Mode, Op};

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
            flat_text: super::layout::ir::StrSlice::EMPTY,
            flat_width: 0,
        },
        Op::Text {
            text: a,
            width: 5,
            indent_at_line_start: true,
        },
        Op::SoftLine {
            flat_text: super::layout::ir::StrSlice::SPACE,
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
            flat_text: super::layout::ir::StrSlice::EMPTY,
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
    use super::layout::engine::{EngineOptions, render_with_options};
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
                compile_layout_program_with_inlining(&lang, block, 50, enable_group_inlining);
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
    use super::layout::engine::{EngineOptions, render_with_options};
    use super::layout::ir::{LayoutProgram, Op, OpRange};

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
    use super::layout::engine::{EngineOptions, render_with_options};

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
    let prog = compile_layout_program_with_inlining(&lang, &dedent_seq, 7, true);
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
    use super::layout::engine::{EngineOptions, render_with_options};
    use super::layout::ir::{Candidate, CandidateFit, LayoutProgram, Mode, Op, StrSlice};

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
    let mut adapter = LayoutAdapter::new("  ", 80);
    let preferred = LayoutBlock::consistent(LayoutBreakMode::Space, "", "", "(", ")", Vec::new())
        .with_preferred_inner_breaks();
    adapter.begin_layout(&preferred).unwrap();
    adapter.begin_group(LayoutGroup::IndependentBreaks).unwrap();
    assert_eq!(
        adapter.dedent(),
        Err(RenderError::DedentUnderflow {
            path: RenderPath::Layout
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
    use super::layout::engine::{EngineOptions, render_with_options};
    use super::layout::ir::{CallScope, Candidate, CandidateFit, LayoutProgram, Mode, Op, OpRange};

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
                super::layout::engine::TraceEvent::AdaptiveCommit { candidate_index: 0 }
            )
        })
        .expect("inner adaptive must genuinely commit before outer rolls back");
    let outer_rollback_pos = trace_b2
        .iter()
        .position(|e| {
            matches!(
                e,
                super::layout::engine::TraceEvent::AdaptiveRollback { candidate_index: 2 }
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
fn inlineable_zero_width_containers_keep_layout_probe_ops_linear() {
    use super::layout::engine::{EngineOptions, render_with_options};

    let lang = TestLang {
        opaque_comments: true,
        ..test_lang("  ")
    };
    let count = 10_000usize;

    let build_and_check = |nodes: Vec<CodeNode>| {
        let mut all = nodes;
        // Force LayoutAdapter routing via trailing newline + soft break.
        all.push(CodeNode::Newline);
        all.push(CodeNode::SoftBreak);
        let block = CodeBlock { nodes: all };
        assert!(
            requires_layout_adapter(&block.nodes),
            "stress input must route to LayoutAdapter"
        );
        let program = compile_layout_program_with_inlining(&lang, &block, 80, true);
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
    use super::layout::ir::{CallScope, Candidate, CandidateFit, LayoutProgram, Op};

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
    let inner_body = nested_dyn.push_ops([Op::SoftLine {
        flat_text: super::layout::ir::StrSlice::SPACE,
        flat_width: 1,
    }]);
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
                range: super::layout::ir::OpRange::EMPTY,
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
    let err = super::layout::engine::render(&cyclic_root, "  ", 2, 80).unwrap_err();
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
    let err = super::layout::engine::render(&cyclic_fallback, "  ", 2, 80).unwrap_err();
    assert!(matches!(
        err.render(),
        Some(RenderError::InternalLayoutInvariant {
            violation: LayoutInvariantViolation::CyclicCallGraph { .. }
        })
    ));
}

#[test]
fn probe_overlay_handles_ancestor_if_break_invalid_group_and_epoch_wraparound() {
    use super::layout::engine::{render, render_with_initial_epoch_for_test};
    use super::layout::ir::{GroupId, LayoutProgram, Mode, Op, OpRange, StrSlice};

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
fn bypassed_preparation_unbalanced_layout_body_fails_closed_on_both_direct_and_layout() {
    let ts = TypeScript::new();
    let imports = ImportGroup::new();
    let renderer = CodeRenderer::new(&ts, &imports, 80);

    for (bad_nodes, coupled_edges, expected_path) in [
        (vec![CodeNode::Indent], false, RenderPath::Direct),
        (
            vec![CodeNode::Indent, CodeNode::SoftBreak],
            false,
            RenderPath::Layout,
        ),
        (vec![CodeNode::Indent], true, RenderPath::Layout),
    ] {
        let mut group =
            LayoutBlock::consistent(LayoutBreakMode::Space, "(", ")", "(", ")", Vec::new());
        if coupled_edges {
            group = group.with_coupled_edges();
        }
        *group.nodes_mut() = bad_nodes.clone();
        let block = CodeBlock {
            nodes: vec![CodeNode::Layout(group)],
        };
        assert_eq!(
            requires_layout_adapter(&block.nodes),
            expected_path == RenderPath::Layout
        );
        let err = renderer.render_prepared(&block).unwrap_err();
        assert_eq!(
            err.render(),
            Some(&RenderError::UnbalancedLayoutIndent {
                path: expected_path,
            })
        );

        let mut preferred =
            LayoutBlock::consistent(LayoutBreakMode::Space, "", "", "(", ")", Vec::new())
                .with_preferred_inner_breaks();
        *preferred.nodes_mut() = bad_nodes;
        let pblock = CodeBlock {
            nodes: vec![CodeNode::Layout(preferred)],
        };
        let err = renderer.render_prepared(&pblock).unwrap_err();
        assert_eq!(
            err.render(),
            Some(&RenderError::UnbalancedLayoutIndent {
                path: RenderPath::Layout,
            })
        );
    }

    // DirectAdapter and LayoutAdapter both reject unmatched layout ends and
    // unmatched line-suffix ends.
    let mut direct = DirectAdapter::new("  ", 80);
    assert_eq!(
        direct.end_line_suffix(),
        Err(RenderError::UnmatchedLayoutEnd {
            path: RenderPath::Direct,
        }
        .into())
    );
    let mut layout = LayoutAdapter::new("  ", 80);
    assert_eq!(
        layout.end_line_suffix(),
        Err(RenderError::UnmatchedLayoutEnd {
            path: RenderPath::Layout,
        }
        .into())
    );
}

#[test]
fn direct_and_layout_enforce_capacity_overflow_and_per_unit_indent_width() {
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

    // LayoutAdapter IndentBytes overflow on actual render().
    let mut layout_prog = super::layout::ir::LayoutProgram::new();
    let x = layout_prog.intern_str("x");
    layout_prog.root = layout_prog.push_ops([
        super::layout::ir::Op::IndentDelta {
            delta: isize::MAX,
            conditional: false,
        },
        super::layout::ir::Op::Text {
            text: x,
            width: 1,
            indent_at_line_start: true,
        },
    ]);
    assert_eq!(
        super::layout::engine::render(&layout_prog, "\u{200b}", 0, 80),
        Err(RenderError::OutputCapacityOverflow {
            path: RenderPath::Layout,
            kind: RenderCapacityOverflow::IndentBytes,
        }
        .into())
    );

    // Per-unit indent width matches across Direct and Layout even for 2-level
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
            let layout = LayoutBlock::consistent(
                LayoutBreakMode::Space,
                "",
                "",
                "(",
                ")",
                vec![
                    CodeNode::Dedent,
                    CodeNode::Literal("1.0".to_owned()),
                    CodeNode::Indent,
                ],
            )
            .with_preferred_inner_breaks();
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

#[test]
fn declarative_layout_carrier_helpers_and_validation_invariants() {
    use crate::code_node::{
        CandidateEdgeWrap, ChoiceRecipe, CoupledEdgeShape, FallbackTemplate, GroupBinding,
        LayoutForceBreak, LeadingCandidateFit, LeadingCandidateTemplate, SuffixBreakPolicy,
        SuffixWidthMode,
    };
    use crate::lang::layout::{line_suffix, line_suffix_boundary, ordered_choice};

    // Empty group is empty; forced group with IfBroken trailing separator is non-empty;
    // boundary is non-empty so empty-block guards never drop it.
    let empty_group = CodeBlock {
        nodes: vec![CodeNode::Layout(LayoutBlock::consistent(
            LayoutBreakMode::Space,
            "",
            "",
            "",
            "",
            Vec::new(),
        ))],
    };
    assert!(empty_group.is_empty());
    let forced_if_broken_empty = CodeBlock {
        nodes: vec![CodeNode::Layout(
            LayoutBlock::consistent(LayoutBreakMode::Space, "", "", "", "", Vec::new())
                .with_trailing_comma(TrailingCommaPolicy::IfBroken)
                .with_force_break(true),
        )],
    };
    assert!(!forced_if_broken_empty.is_empty());
    assert_eq!(render_block(&forced_if_broken_empty, 80), ",");

    // TrailingCommaPolicy::Always on a Choice forces fallback consistently with Group.
    let always_comma_choice = CodeBlock {
        nodes: vec![CodeNode::Layout(
            LayoutBlock::consistent(
                LayoutBreakMode::Space,
                "(",
                ")",
                "(",
                ")",
                vec![CodeNode::Literal("x".to_owned())],
            )
            .with_preferred_inner_breaks()
            .with_trailing_comma(TrailingCommaPolicy::Always),
        )],
    };
    assert_eq!(render_block(&always_comma_choice, 80), "(\n  x,\n)");

    let boundary = line_suffix_boundary();
    assert!(!boundary.is_empty());
    let empty_suffix = line_suffix(
        SuffixWidthMode::IgnoreWidth,
        SuffixBreakPolicy::KeepParent,
        Vec::new(),
    );
    assert!(empty_suffix.is_empty());
    let non_empty_suffix = line_suffix(
        SuffixWidthMode::IgnoreWidth,
        SuffixBreakPolicy::KeepParent,
        vec![CodeNode::Literal(" // note".to_owned())],
    );
    assert!(!non_empty_suffix.is_empty());

    // Closing suffix prevents ends_with_newline / for_inline_composition from
    // penetrating into the layout body and stripping an inner trailing newline.
    let closed_with_newline = CodeBlock {
        nodes: vec![CodeNode::Layout(LayoutBlock::consistent(
            LayoutBreakMode::Space,
            "(",
            ")",
            "(",
            ")",
            vec![CodeNode::Literal("x".to_owned()), CodeNode::Newline],
        ))],
    };
    assert!(!closed_with_newline.ends_with_newline_or_block_close());
    assert!(!closed_with_newline.__sigil_ends_with_newline());
    let inline = closed_with_newline.for_inline_composition();
    assert_eq!(render_block(&inline, 80), "(x\n)");

    // Deserializing a malformed ChoiceRecipe with zero leading candidates fails closed.
    let valid_choice = ordered_choice(
        LayoutBreakMode::Space,
        LayoutForceBreak::Automatic,
        vec![LeadingCandidateTemplate {
            fit: LeadingCandidateFit::Flat,
            prefix: "(".to_owned(),
            suffix: ")".to_owned(),
            edge_wrap: CandidateEdgeWrap::None,
            trailing_separator: None,
        }],
        FallbackTemplate {
            prefix: "(".to_owned(),
            suffix: ")".to_owned(),
            edge_wrap: CandidateEdgeWrap::HardLineIndented {
                extra_indent: 1,
                break_before_suffix: true,
            },
            trailing_separator: None,
        },
        vec![CodeNode::Literal("x".to_owned())],
    );
    let mut malformed_json = serde_json::to_value(&valid_choice).unwrap();
    malformed_json["nodes"][0]["Layout"]["recipe"]["Choice"]["leading"] = serde_json::json!([]);
    let decoded_bad: CodeBlock = serde_json::from_value(malformed_json).unwrap();
    let ts = TypeScript::new();
    let imports = ImportGroup::new();
    let err = CodeRenderer::new(&ts, &imports, 80)
        .render(&decoded_bad)
        .unwrap_err();
    assert!(matches!(
        err.source_preparation(),
        Some(SourcePreparationError::InvalidRewrittenSource {
            violation: StructureViolation::MalformedLayoutEdges,
            ..
        })
    ));

    // Multiline custom_flat_break fails closed during preparation AND on bypassed
    // render_prepared without panicking in LayoutProgram::intern_str.
    let multiline_flat_break_block = CodeBlock {
        nodes: vec![CodeNode::Layout(
            LayoutBlock::consistent(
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
            .with_custom_flat_break(";\n"),
        )],
    };
    let prep_err = CodeRenderer::new(&ts, &imports, 80)
        .render(&multiline_flat_break_block)
        .unwrap_err();
    assert!(matches!(
        prep_err.source_preparation(),
        Some(SourcePreparationError::InvalidRewrittenSource {
            violation: StructureViolation::MalformedLayoutEdges,
            ..
        })
    ));
    let bypassed_err = CodeRenderer::new(&ts, &imports, 80)
        .render_prepared(&multiline_flat_break_block)
        .unwrap_err();
    assert_eq!(
        bypassed_err.render(),
        Some(&RenderError::InternalLayoutInvariant {
            violation: LayoutInvariantViolation::MultilineFlatBreak,
        })
    );

    // Root-level, indented-level, and adopted negative-dip body (`%<x%>`) inside
    // layouts requiring balanced body indent (including Coupled(InlineLeading))
    // all report MalformedLayoutEdges, while Nested([Dedent]) at root depth 0
    // still reports UnbalancedIndent and legal cross-Nested relative indent succeeds.
    let neg_dip_body = vec![
        CodeNode::Dedent,
        CodeNode::Literal("x".to_owned()),
        CodeNode::Indent,
    ];
    let inline_leading_neg_dip =
        LayoutBlock::consistent(LayoutBreakMode::Space, "", "", "", "", neg_dip_body.clone())
            .with_coupled_shape(CoupledEdgeShape::InlineLeading {
                broken_leading_prefix: "| ".to_owned(),
            });
    for layout in [
        LayoutBlock::consistent(
            LayoutBreakMode::Space,
            "(",
            ")",
            "(",
            ")",
            neg_dip_body.clone(),
        )
        .with_coupled_edges(),
        inline_leading_neg_dip.clone(),
        LayoutBlock::consistent(
            LayoutBreakMode::Space,
            "(",
            ")",
            "(",
            ")",
            neg_dip_body.clone(),
        )
        .with_separate_inner_edges(),
        LayoutBlock::consistent(LayoutBreakMode::Space, "", "", "(", ")", neg_dip_body)
            .with_preferred_inner_breaks(),
    ] {
        let root_block = CodeBlock {
            nodes: vec![CodeNode::Layout(layout.clone())],
        };
        let root_err = CodeRenderer::new(&ts, &imports, 80)
            .render(&root_block)
            .unwrap_err();
        assert!(matches!(
            root_err.source_preparation(),
            Some(SourcePreparationError::InvalidRewrittenSource {
                violation: StructureViolation::MalformedLayoutEdges,
                ..
            })
        ));
        let indented_block = CodeBlock {
            nodes: vec![CodeNode::Indent, CodeNode::Layout(layout), CodeNode::Dedent],
        };
        let indented_err = CodeRenderer::new(&ts, &imports, 80)
            .render(&indented_block)
            .unwrap_err();
        assert!(matches!(
            indented_err.source_preparation(),
            Some(SourcePreparationError::InvalidRewrittenSource {
                violation: StructureViolation::MalformedLayoutEdges,
                ..
            })
        ));
    }
    let adopted_neg_dip = CodeBlock {
        nodes: vec![CodeNode::Layout(
            LayoutBlock::consistent(
                LayoutBreakMode::Space,
                " = ",
                "",
                " =",
                "",
                vec![CodeNode::Layout(inline_leading_neg_dip)],
            )
            .with_coupled_shape(CoupledEdgeShape::IndentedOpen {
                broken_leading_prefix: String::new(),
            })
            .with_group_binding(GroupBinding::AdoptDirectChild),
        )],
    };
    let adopted_err = CodeRenderer::new(&ts, &imports, 80)
        .render(&adopted_neg_dip)
        .unwrap_err();
    assert!(matches!(
        adopted_err.source_preparation(),
        Some(SourcePreparationError::InvalidRewrittenSource {
            violation: StructureViolation::MalformedLayoutEdges,
            ..
        })
    ));

    let root_nested_dedent = CodeBlock {
        nodes: vec![CodeNode::Nested(CodeBlock {
            nodes: vec![CodeNode::Dedent, CodeNode::Indent],
        })],
    };
    let err = CodeRenderer::new(&ts, &imports, 80)
        .render(&root_nested_dedent)
        .unwrap_err();
    assert!(matches!(
        err.source_preparation(),
        Some(SourcePreparationError::InvalidRewrittenSource {
            violation: StructureViolation::UnbalancedIndent { depth: -1 },
            ..
        })
    ));

    let cross_nested_legal = CodeBlock {
        nodes: vec![
            CodeNode::Indent,
            CodeNode::Nested(CodeBlock {
                nodes: vec![
                    CodeNode::Dedent,
                    CodeNode::Literal("ok".to_owned()),
                    CodeNode::Indent,
                ],
            }),
            CodeNode::Dedent,
        ],
    };
    assert_eq!(
        CodeRenderer::new(&ts, &imports, 80)
            .render(&cross_nested_legal)
            .unwrap(),
        "ok"
    );

    // Lowerer returning LineSuffix for FloatValue or TypeName is rejected.
    #[derive(Debug)]
    struct SuffixLowererLang {
        return_boundary_for_type: bool,
    }
    impl RendererLang for SuffixLowererLang {
        fn file_extension(&self) -> &str {
            "suf"
        }
        fn line_comment_prefix(&self) -> &str {
            "//"
        }
        fn lower_type_name(&self, _type_name: &TypeName) -> Result<CodeBlock, SigilStitchError> {
            if self.return_boundary_for_type {
                Ok(line_suffix_boundary())
            } else {
                Ok(line_suffix(
                    SuffixWidthMode::IgnoreWidth,
                    SuffixBreakPolicy::KeepParent,
                    vec![CodeNode::Literal("// note".to_owned())],
                ))
            }
        }
        fn lower_float_value(&self, _value: &FloatValue) -> Result<CodeBlock, SigilStitchError> {
            Ok(line_suffix(
                SuffixWidthMode::IgnoreWidth,
                SuffixBreakPolicy::KeepParent,
                vec![CodeNode::Literal("// -0.0".to_owned())],
            ))
        }
    }
    let fv = FloatValue::from_f32(-0.0);
    let float_err = CodeRenderer::new(
        &SuffixLowererLang {
            return_boundary_for_type: false,
        },
        &imports,
        80,
    )
    .render(&CodeBlock::of("%L", (fv,)).unwrap())
    .unwrap_err();
    assert!(matches!(
        float_err.source_preparation(),
        Some(SourcePreparationError::InvalidFloatValueLowering { language, .. })
            if language == "suf"
    ));
    for boundary_mode in [false, true] {
        let type_err = CodeRenderer::new(
            &SuffixLowererLang {
                return_boundary_for_type: boundary_mode,
            },
            &imports,
            80,
        )
        .render(&CodeBlock::of("%T", (TypeName::primitive("T"),)).unwrap())
        .unwrap_err();
        assert!(matches!(
            type_err.source_preparation(),
            Some(SourcePreparationError::InvalidTypeNameLowering { language, .. })
                if language == "suf"
        ));
    }

    // force_fallback Choice nested inside BOTH Flat `(Flat, true)` AND Adaptive
    // `(Flat, false)` still forces expansion, and trailing_separator in
    // CandidateEdgeWrap::None places the separator before a trailing SoftBreak.
    let inner_forced = ordered_choice(
        LayoutBreakMode::Space,
        LayoutForceBreak::Forced,
        vec![LeadingCandidateTemplate {
            fit: LeadingCandidateFit::Flat,
            prefix: "[".to_owned(),
            suffix: "]".to_owned(),
            edge_wrap: CandidateEdgeWrap::None,
            trailing_separator: None,
        }],
        FallbackTemplate {
            prefix: "[".to_owned(),
            suffix: "]".to_owned(),
            edge_wrap: CandidateEdgeWrap::HardLineIndented {
                extra_indent: 1,
                break_before_suffix: true,
            },
            trailing_separator: None,
        },
        vec![CodeNode::Literal("v".to_owned())],
    );
    let outer_flat_choice = ordered_choice(
        LayoutBreakMode::Space,
        LayoutForceBreak::Automatic,
        vec![LeadingCandidateTemplate {
            fit: LeadingCandidateFit::Flat,
            prefix: "f(".to_owned(),
            suffix: ")".to_owned(),
            edge_wrap: CandidateEdgeWrap::None,
            trailing_separator: None,
        }],
        FallbackTemplate {
            prefix: "f(".to_owned(),
            suffix: ")".to_owned(),
            edge_wrap: CandidateEdgeWrap::HardLineIndented {
                extra_indent: 1,
                break_before_suffix: true,
            },
            trailing_separator: None,
        },
        inner_forced.nodes.clone(),
    );
    assert_eq!(
        render_block(&outer_flat_choice, 80),
        "f(\n  [\n    v\n  ]\n)"
    );

    let outer_adaptive_flat_choice = ordered_choice(
        LayoutBreakMode::Space,
        LayoutForceBreak::Automatic,
        vec![LeadingCandidateTemplate {
            fit: LeadingCandidateFit::Adaptive {
                flat_body_soft_breaks: true,
            },
            prefix: "f(".to_owned(),
            suffix: ")".to_owned(),
            edge_wrap: CandidateEdgeWrap::None,
            trailing_separator: None,
        }],
        FallbackTemplate {
            prefix: "f(".to_owned(),
            suffix: ")".to_owned(),
            edge_wrap: CandidateEdgeWrap::HardLineIndented {
                extra_indent: 1,
                break_before_suffix: true,
            },
            trailing_separator: None,
        },
        inner_forced.nodes,
    );
    assert_eq!(
        render_block(&outer_adaptive_flat_choice, 80),
        "f([\n  v\n])"
    );

    let none_wrap_trailing = CodeBlock {
        nodes: vec![CodeNode::Layout(LayoutBlock::choice(
            ChoiceRecipe::new(
                LayoutBreakMode::Space,
                true,
                vec![LeadingCandidateTemplate {
                    fit: LeadingCandidateFit::Flat,
                    prefix: "(".to_owned(),
                    suffix: ")".to_owned(),
                    edge_wrap: CandidateEdgeWrap::None,
                    trailing_separator: None,
                }],
                FallbackTemplate {
                    prefix: "(".to_owned(),
                    suffix: ")".to_owned(),
                    edge_wrap: CandidateEdgeWrap::None,
                    trailing_separator: Some(",".to_owned()),
                },
            ),
            vec![CodeNode::Literal("x".to_owned()), CodeNode::SoftBreak],
        ))],
    };
    assert_eq!(render_block(&none_wrap_trailing, 80), "(x,\n)");
}

#[test]
fn all_lines_choice_with_type_ref_and_float_value_is_invariant_across_optimizations() {
    use super::layout::engine::{EngineOptions, render_with_options};
    use super::layout::ir::{Candidate, CandidateFit, LayoutProgram, Op, StrSlice};
    use crate::code_node::{
        CandidateEdgeWrap, FallbackTemplate, LayoutForceBreak, LeadingCandidateFit,
        LeadingCandidateTemplate,
    };
    use crate::lang::layout::ordered_choice;
    use crate::lang::rust::Rust;

    // 3-candidate Choice(Flat, AllLines, Fallback) containing both a lowered
    // TypeRef and a lowered FloatValue (each wrapped in Nested by preparation).
    let choice_block = ordered_choice(
        LayoutBreakMode::Space,
        LayoutForceBreak::Automatic,
        vec![
            LeadingCandidateTemplate {
                fit: LeadingCandidateFit::Flat,
                prefix: "let x = (".to_owned(),
                suffix: ");".to_owned(),
                edge_wrap: CandidateEdgeWrap::None,
                trailing_separator: None,
            },
            LeadingCandidateTemplate {
                fit: LeadingCandidateFit::AllLines,
                prefix: "let x = (".to_owned(),
                suffix: ");".to_owned(),
                edge_wrap: CandidateEdgeWrap::HardLineIndented {
                    extra_indent: 1,
                    break_before_suffix: true,
                },
                trailing_separator: Some(",".to_owned()),
            },
        ],
        FallbackTemplate {
            prefix: "let x = (\n  // fallback".to_owned(),
            suffix: ");".to_owned(),
            edge_wrap: CandidateEdgeWrap::HardLineIndented {
                extra_indent: 1,
                break_before_suffix: true,
            },
            trailing_separator: Some(",".to_owned()),
        },
        vec![
            CodeNode::TypeRef(TypeName::primitive("f64")),
            CodeNode::Literal(",".to_owned()),
            CodeNode::SoftBreak,
            CodeNode::FloatValue(FloatValue::from_f64(1.5)),
        ],
    );

    let rust = Rust::new();
    // Width 68 forces Flat (`let x = (f64, ::core::primitive::f64::from_bits(0x...));`,
    // 76 cols) to overflow while AllLines (`    ::core::primitive::f64::from_bits(0x...),`,
    // 64 cols) fits cleanly with zero rollbacks.
    let mut outputs = Vec::new();
    for enable_group_inlining in [false, true] {
        let program =
            compile_layout_program_with_inlining(&rust, &choice_block, 68, enable_group_inlining);
        for enable_pruning in [false, true] {
            let (out, stats, _) = render_with_options(
                &program,
                rust.indent_unit(),
                text_display_width(rust.indent_unit()),
                68,
                EngineOptions {
                    enable_pruning,
                    ..EngineOptions::default()
                },
            )
            .unwrap();
            assert_eq!(stats.rollbacks, 0);
            assert_eq!(stats.adaptive_attempts, 0);
            outputs.push(out);
        }
    }
    assert!(outputs.windows(2).all(|pair| pair[0] == pair[1]));
    assert!(
        outputs[0].starts_with("let x = (\n    f64,\n    ::core::primitive::f64::from_bits("),
        "{}",
        outputs[0]
    );
    assert!(!outputs[0].contains("// fallback"), "{}", outputs[0]);

    // A trivially-deterministic unforced group whose GroupId IS referenced by
    // Op::IfBreak must still be rejected in AllLines so probe and execute cannot diverge.
    let mut prog = LayoutProgram::new();
    let gid = prog.reserve_group();
    let a = prog.intern_str("a");
    let b = prog.intern_str("b");
    let body = prog.push_ops([Op::Text {
        text: a,
        width: 1,
        indent_at_line_start: true,
    }]);
    prog.finalize_group(gid, body, false);
    let broken_r = prog.push_ops([Op::Text {
        text: b,
        width: 1,
        indent_at_line_start: true,
    }]);
    let cand = prog.push_ops([
        Op::Group {
            id: gid,
            body,
            force_break: false,
        },
        Op::IfBreak {
            group: gid,
            broken: broken_r,
            flat: super::layout::ir::OpRange::EMPTY,
        },
    ]);
    let err = prog
        .push_candidates(&[
            Candidate {
                range: cand,
                fit: CandidateFit::AllLines,
            },
            Candidate {
                range: body,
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
    let _ = StrSlice::EMPTY;
}

#[test]
fn line_suffix_transactions_eof_multiline_boundary_and_break_parent() {
    use super::layout::engine::{EngineOptions, render_with_options};
    use super::layout::ir::{Candidate, CandidateFit, LayoutProgram, Mode, Op};
    use crate::code_node::{
        CandidateEdgeWrap, FallbackTemplate, LayoutForceBreak, LeadingCandidateFit,
        LeadingCandidateTemplate, SuffixBreakPolicy, SuffixWidthMode,
    };
    use crate::lang::layout::{
        ChoiceSuffixBreak, LayoutDelimiters, line_suffix, line_suffix_boundary, ordered_choice,
    };

    // 1. Suffix(S) -> HardLine -> Text(B) flushes S before newline without losing B.
    let preserve_tail = CodeBlock {
        nodes: vec![
            CodeNode::Literal("A".to_owned()),
            CodeNode::Nested(line_suffix(
                SuffixWidthMode::IgnoreWidth,
                SuffixBreakPolicy::KeepParent,
                vec![CodeNode::Literal(" // S".to_owned())],
            )),
            CodeNode::Newline,
            CodeNode::Literal("B".to_owned()),
        ],
    };
    assert_eq!(render_block(&preserve_tail, 80), "A // S\nB");

    // 2. Adaptive -> Suffix -> EndAdaptiveCandidate -> ; -> EOF measures MeasureWidth
    //    suffixes accurately at EOF while ignoring IgnoreWidth suffixes.
    let make_eof_suffix_choice = |mode: SuffixWidthMode| CodeBlock {
        nodes: vec![
            CodeNode::Nested(ordered_choice(
                LayoutBreakMode::Space,
                LayoutForceBreak::Automatic,
                vec![LeadingCandidateTemplate {
                    fit: LeadingCandidateFit::Adaptive {
                        flat_body_soft_breaks: true,
                    },
                    prefix: String::new(),
                    suffix: String::new(),
                    edge_wrap: CandidateEdgeWrap::None,
                    trailing_separator: None,
                }],
                FallbackTemplate {
                    prefix: "(\n".to_owned(),
                    suffix: "\n)".to_owned(),
                    edge_wrap: CandidateEdgeWrap::None,
                    trailing_separator: None,
                },
                vec![
                    CodeNode::Literal("foo".to_owned()),
                    CodeNode::Nested(line_suffix(
                        mode,
                        SuffixBreakPolicy::KeepParent,
                        vec![CodeNode::Literal(" // long_note".to_owned())],
                    )),
                ],
            )),
            CodeNode::Literal(";".to_owned()),
        ],
    };
    assert_eq!(
        render_block(&make_eof_suffix_choice(SuffixWidthMode::MeasureWidth), 10),
        "(\nfoo // long_note\n);"
    );
    assert_eq!(
        render_block(&make_eof_suffix_choice(SuffixWidthMode::IgnoreWidth), 10),
        "foo; // long_note"
    );

    // 3. Two-level nested Adaptive checkpoints:
    //    S0 enqueued before CP1 -> CP1 flushes S0 via HardLine & enqueues S1 ->
    //    CP2 flushes S1 via HardLine & enqueues S2.
    let build_nested_suffix_program = |cp2_overflows: bool, cp1_tail_overflows: bool| {
        let mut p = LayoutProgram::new();
        let s0_t = p.intern_str(" // S0");
        let s1_t = p.intern_str(" // S1");
        let s2_t = p.intern_str(" // S2");
        let a_t = p.intern_str("a");
        let b_t = p.intern_str("b");
        let c_t = p.intern_str(if cp2_overflows {
            "cccccccccccccccc"
        } else {
            "c"
        });
        let fb2_t = p.intern_str("fb2");
        let tail1_t = p.intern_str(if cp1_tail_overflows {
            "dddddddddddddddd"
        } else {
            "d"
        });
        let fb1_t = p.intern_str("fb1");

        let s0 = p.push_ops([Op::Text {
            text: s0_t,
            width: 6,
            indent_at_line_start: true,
        }]);
        let s1 = p.push_ops([Op::Text {
            text: s1_t,
            width: 6,
            indent_at_line_start: true,
        }]);
        let s2 = p.push_ops([Op::Text {
            text: s2_t,
            width: 6,
            indent_at_line_start: true,
        }]);
        let cp2_cand = p.push_ops([
            Op::HardLine,
            Op::Text {
                text: c_t,
                width: if cp2_overflows { 16 } else { 1 },
                indent_at_line_start: true,
            },
            Op::LineSuffix {
                range: s2,
                width_mode: ResolvedSuffixWidth::IgnoreWidth,
            },
        ]);
        let cp2_fb = p.push_ops([
            Op::HardLine,
            Op::Text {
                text: fb2_t,
                width: 3,
                indent_at_line_start: true,
            },
        ]);
        let (c2s, c2l) = p
            .push_candidates(&[
                Candidate {
                    range: cp2_cand,
                    fit: CandidateFit::Adaptive {
                        initial_mode: Mode::Flat,
                    },
                },
                Candidate {
                    range: cp2_fb,
                    fit: CandidateFit::Fallback,
                },
            ])
            .unwrap();
        let cp1_cand = p.push_ops([
            Op::HardLine,
            Op::Text {
                text: b_t,
                width: 1,
                indent_at_line_start: true,
            },
            Op::LineSuffix {
                range: s1,
                width_mode: ResolvedSuffixWidth::IgnoreWidth,
            },
            Op::Choice {
                start: c2s,
                len: c2l,
            },
            Op::HardLine,
            Op::Text {
                text: tail1_t,
                width: if cp1_tail_overflows { 16 } else { 1 },
                indent_at_line_start: true,
            },
        ]);
        let cp1_fb = p.push_ops([
            Op::HardLine,
            Op::Text {
                text: fb1_t,
                width: 3,
                indent_at_line_start: true,
            },
        ]);
        let (c1s, c1l) = p
            .push_candidates(&[
                Candidate {
                    range: cp1_cand,
                    fit: CandidateFit::Adaptive {
                        initial_mode: Mode::Flat,
                    },
                },
                Candidate {
                    range: cp1_fb,
                    fit: CandidateFit::Fallback,
                },
            ])
            .unwrap();
        p.root = p.push_ops([
            Op::Text {
                text: a_t,
                width: 1,
                indent_at_line_start: true,
            },
            Op::LineSuffix {
                range: s0,
                width_mode: ResolvedSuffixWidth::IgnoreWidth,
            },
            Op::Choice {
                start: c1s,
                len: c1l,
            },
        ]);
        p
    };

    // Case 3a: CP2 rolls back -> S1 is restored and flushed before fb2; S2 discarded.
    let prog_cp2_rb = build_nested_suffix_program(true, false);
    let (out_cp2_rb, stats_cp2_rb, _) =
        render_with_options(&prog_cp2_rb, "  ", 2, 10, EngineOptions::default()).unwrap();
    assert_eq!(out_cp2_rb, "a // S0\nb // S1\nfb2\nd");
    assert_eq!(stats_cp2_rb.rollbacks, 1);

    // Case 3b: CP2 commits, then CP1 rolls back -> S0 restored; S1 & S2 discarded.
    let prog_cp1_rb = build_nested_suffix_program(false, true);
    let (out_cp1_rb, stats_cp1_rb, _) =
        render_with_options(&prog_cp1_rb, "  ", 2, 10, EngineOptions::default()).unwrap();
    assert_eq!(out_cp1_rb, "a // S0\nfb1");
    assert_eq!(stats_cp1_rb.rollbacks, 1);

    // Case 3c: Rollback budget 0 and 1 preserve S0 cleanly without suffix loss.
    let (out_b0, _, _) = render_with_options(
        &prog_cp2_rb,
        "  ",
        2,
        10,
        EngineOptions {
            rollback_budget: 0,
            ..EngineOptions::default()
        },
    )
    .unwrap();
    assert_eq!(out_b0, "a // S0\nfb1");
    let (out_b1, _, _) = render_with_options(
        &prog_cp2_rb,
        "  ",
        2,
        10,
        EngineOptions {
            rollback_budget: 1,
            ..EngineOptions::default()
        },
    )
    .unwrap();
    assert_eq!(out_b1, "a // S0\nb // S1\nfb2\nd");

    // 4. Multiline MeasureWidth vs IgnoreWidth suffix inside AllLines, plus
    //    external pending MeasureWidth suffix entering AllLines.
    let make_multiline_all_lines = |mode: SuffixWidthMode| {
        ordered_choice(
            LayoutBreakMode::Space,
            LayoutForceBreak::Automatic,
            vec![LeadingCandidateTemplate {
                fit: LeadingCandidateFit::AllLines,
                prefix: "head".to_owned(),
                suffix: String::new(),
                edge_wrap: CandidateEdgeWrap::None,
                trailing_separator: None,
            }],
            FallbackTemplate {
                prefix: "fb".to_owned(),
                suffix: String::new(),
                edge_wrap: CandidateEdgeWrap::None,
                trailing_separator: None,
            },
            vec![CodeNode::Nested(line_suffix(
                mode,
                SuffixBreakPolicy::KeepParent,
                vec![CodeNode::Literal("a\nvery_long_second_line".to_owned())],
            ))],
        )
    };
    assert_eq!(
        render_block(&make_multiline_all_lines(SuffixWidthMode::MeasureWidth), 12),
        "fba\nvery_long_second_line"
    );
    assert_eq!(
        render_block(&make_multiline_all_lines(SuffixWidthMode::IgnoreWidth), 12),
        "heada\nvery_long_second_line"
    );

    let external_into_all_lines = CodeBlock {
        nodes: vec![
            CodeNode::Literal("pre".to_owned()),
            CodeNode::Nested(line_suffix(
                SuffixWidthMode::MeasureWidth,
                SuffixBreakPolicy::KeepParent,
                vec![CodeNode::Literal(" // wide_suffix".to_owned())],
            )),
            CodeNode::Nested(ordered_choice(
                LayoutBreakMode::Space,
                LayoutForceBreak::Automatic,
                vec![LeadingCandidateTemplate {
                    fit: LeadingCandidateFit::AllLines,
                    prefix: String::new(),
                    suffix: String::new(),
                    edge_wrap: CandidateEdgeWrap::None,
                    trailing_separator: None,
                }],
                FallbackTemplate {
                    prefix: "FALLBACK:".to_owned(),
                    suffix: String::new(),
                    edge_wrap: CandidateEdgeWrap::None,
                    trailing_separator: None,
                },
                vec![
                    CodeNode::Literal("x".to_owned()),
                    CodeNode::Newline,
                    CodeNode::Literal("y".to_owned()),
                ],
            )),
        ],
    };
    assert_eq!(
        render_block(&external_into_all_lines, 12),
        "preFALLBACK:x // wide_suffix\ny"
    );

    // 5. LineSuffixBoundary flushes in Flat without double newline in Expanded.
    let boundary_group = CodeBlock {
        nodes: vec![CodeNode::Layout(LayoutBlock::consistent(
            LayoutBreakMode::Space,
            "",
            "",
            "",
            "",
            vec![
                CodeNode::Literal("a".to_owned()),
                CodeNode::Nested(line_suffix(
                    SuffixWidthMode::IgnoreWidth,
                    SuffixBreakPolicy::KeepParent,
                    vec![CodeNode::Literal(" // c".to_owned())],
                )),
                CodeNode::SoftBreak,
                CodeNode::Nested(line_suffix_boundary()),
                CodeNode::Literal("b".to_owned()),
            ],
        ))],
    };
    // Flat probe sees boundary with pending suffix and overflows, expanding the
    // SoftBreak which flushes `// c` so boundary emits no extra blank line.
    assert_eq!(render_block(&boundary_group, 80), "a // c\nb");

    // Direct flat flush when no SoftBreak precedes boundary (without Nested wrapper
    // so the remaining ops in the same range follow Op::LineSuffixBoundary directly).
    let direct_boundary = CodeBlock {
        nodes: vec![
            CodeNode::Literal("a".to_owned()),
            CodeNode::Layout(LayoutBlock::line_suffix(
                SuffixWidthMode::IgnoreWidth,
                SuffixBreakPolicy::KeepParent,
                vec![CodeNode::Literal(" // c".to_owned())],
            )),
            CodeNode::Layout(LayoutBlock::line_suffix_boundary()),
            CodeNode::Literal("b".to_owned()),
        ],
    };
    assert_eq!(render_block(&direct_boundary, 80), "a // c\nb");

    // 6. BreakParent inside Adaptive(Flat) triggers rollback, while an enclosing
    //    Choice stops upward propagates_break from an inner broken group.
    let break_parent_adaptive = ordered_choice(
        LayoutBreakMode::Space,
        LayoutForceBreak::Automatic,
        vec![LeadingCandidateTemplate {
            fit: LeadingCandidateFit::Adaptive {
                flat_body_soft_breaks: true,
            },
            prefix: "(".to_owned(),
            suffix: ")".to_owned(),
            edge_wrap: CandidateEdgeWrap::None,
            trailing_separator: None,
        }],
        FallbackTemplate {
            prefix: "(".to_owned(),
            suffix: ")".to_owned(),
            edge_wrap: CandidateEdgeWrap::HardLineIndented {
                extra_indent: 1,
                break_before_suffix: true,
            },
            trailing_separator: None,
        },
        vec![
            CodeNode::Literal("a,".to_owned()),
            CodeNode::Nested(line_suffix(
                SuffixWidthMode::IgnoreWidth,
                SuffixBreakPolicy::BreakParent,
                vec![CodeNode::Literal(" // item".to_owned())],
            )),
            CodeNode::SoftBreak,
            CodeNode::Literal("b".to_owned()),
        ],
    );
    assert_eq!(
        render_block(&break_parent_adaptive, 80),
        "(\n  a, // item\n  b\n)"
    );

    // Inner group breaks due to break_parent, but outer hugging Choice keeps `f({` compact.
    let inner_obj_with_comment = crate::lang::layout::delimited_coupled(
        LayoutDelimiters::asymmetric("{ ", " }", "{", "}"),
        LayoutBreakMode::Space,
        TrailingCommaPolicy::Never,
        ",",
        vec![
            CodeNode::Literal("a: 1,".to_owned()),
            CodeNode::Nested(line_suffix(
                SuffixWidthMode::IgnoreWidth,
                SuffixBreakPolicy::BreakParent,
                vec![CodeNode::Literal(" // A".to_owned())],
            )),
            CodeNode::SoftBreak,
            CodeNode::Literal("b: 2".to_owned()),
        ],
    );
    let hugging_call = crate::lang::layout::prefer_inner_choice(
        LayoutDelimiters::symmetric("f(", ")"),
        ChoiceSuffixBreak::NewLine,
        None,
        LayoutBreakMode::Space,
        vec![CodeNode::Nested(inner_obj_with_comment.clone())],
    );
    assert_eq!(
        render_block(&hugging_call, 80),
        "f({\n  a: 1, // A\n  b: 2\n})"
    );

    // Non-hugging outer LayoutGroup propagates break_parent upward through Nested.
    let outer_group_call = crate::lang::layout::delimited_coupled(
        LayoutDelimiters::symmetric("f(", ")"),
        LayoutBreakMode::Space,
        TrailingCommaPolicy::Never,
        ",",
        vec![CodeNode::Nested(inner_obj_with_comment)],
    );
    assert_eq!(
        render_block(&outer_group_call, 80),
        "f(\n  {\n    a: 1, // A\n    b: 2\n  }\n)"
    );

    // 7. DirectAdapter handles line_suffix (including comment_text, multiline,
    //    hard_break flush, multiline comment flush, EOF flush, and MeasureWidth),
    //    line_suffix_boundary, custom_flat_break, Choice, AdoptDirectChild, and
    //    fail-closed nesting checks symmetrically with LayoutAdapter.
    let mut direct = DirectAdapter::new("  ", 80);
    direct.begin_group(LayoutGroup::IndependentBreaks).unwrap();
    direct.raw_text("a").unwrap();
    direct
        .begin_line_suffix(
            ResolvedSuffixWidth::MeasureWidth,
            SuffixBreakPolicy::KeepParent,
            false,
        )
        .unwrap();
    // Nested begin_line_suffix and closing outer group/layout while capturing fail closed.
    assert_eq!(
        direct.begin_line_suffix(
            ResolvedSuffixWidth::IgnoreWidth,
            SuffixBreakPolicy::KeepParent,
            false,
        ),
        Err(RenderError::InternalLayoutInvariant {
            violation: LayoutInvariantViolation::DisallowedLineSuffixOp { op_index: 0 },
        }
        .into())
    );
    assert_eq!(
        direct.end_group(),
        Err(RenderError::UnmatchedGroupEnd {
            path: RenderPath::Direct,
        }
        .into())
    );
    direct.ensure_indent().unwrap();
    direct
        .comment_text(" // d", CommentLayout::WidthAware)
        .unwrap();
    direct.hard_break().unwrap();
    direct.raw_text("cont").unwrap();
    direct.end_line_suffix().unwrap();
    direct.line_suffix_boundary().unwrap();
    direct.raw_text("b").unwrap();
    direct
        .begin_line_suffix(
            ResolvedSuffixWidth::IgnoreWidth,
            SuffixBreakPolicy::KeepParent,
            false,
        )
        .unwrap();
    direct.raw_text(" // eof").unwrap();
    direct.end_line_suffix().unwrap();
    direct.end_group().unwrap();
    assert_eq!(direct.finish().unwrap(), "a // d\ncont\nb // eof");

    // Multiline comment_text flushes pending suffixes before its internal newline.
    let mut direct_multiline_comment = DirectAdapter::new("  ", 80);
    direct_multiline_comment
        .begin_group(LayoutGroup::IndependentBreaks)
        .unwrap();
    direct_multiline_comment.raw_text("a").unwrap();
    direct_multiline_comment
        .begin_line_suffix(
            ResolvedSuffixWidth::IgnoreWidth,
            SuffixBreakPolicy::KeepParent,
            false,
        )
        .unwrap();
    direct_multiline_comment.raw_text(" // suf").unwrap();
    direct_multiline_comment.end_line_suffix().unwrap();
    direct_multiline_comment
        .comment_text(" // c1\n// c2", CommentLayout::WidthAware)
        .unwrap();
    direct_multiline_comment.end_group().unwrap();
    assert_eq!(
        direct_multiline_comment.finish().unwrap(),
        "a // c1 // suf\n// c2"
    );

    let mut direct_hb = DirectAdapter::new("  ", 80);
    direct_hb
        .begin_group(LayoutGroup::IndependentBreaks)
        .unwrap();
    direct_hb.raw_text("x").unwrap();
    direct_hb
        .begin_line_suffix(
            ResolvedSuffixWidth::IgnoreWidth,
            SuffixBreakPolicy::KeepParent,
            false,
        )
        .unwrap();
    direct_hb.raw_text(" // hb").unwrap();
    direct_hb.end_line_suffix().unwrap();
    direct_hb.hard_break().unwrap();
    direct_hb.raw_text("y").unwrap();
    direct_hb.end_group().unwrap();
    assert_eq!(direct_hb.finish().unwrap(), "x // hb\ny");

    // Unclosed line suffix fails finish() with UnclosedGroup.
    let mut direct_unclosed = DirectAdapter::new("  ", 80);
    direct_unclosed
        .begin_line_suffix(
            ResolvedSuffixWidth::IgnoreWidth,
            SuffixBreakPolicy::KeepParent,
            false,
        )
        .unwrap();
    assert_eq!(
        direct_unclosed.finish(),
        Err(RenderError::UnclosedGroup {
            path: RenderPath::Direct,
        }
        .into())
    );

    let custom_group =
        LayoutBlock::consistent(LayoutBreakMode::Space, "{ ", " }", "{", "}", Vec::new())
            .with_custom_flat_break("; ");
    let mut direct_custom = DirectAdapter::new("  ", 80);
    direct_custom
        .begin_group(LayoutGroup::IndependentBreaks)
        .unwrap();
    direct_custom.begin_layout(&custom_group).unwrap();
    direct_custom.raw_text("a: 1").unwrap();
    direct_custom.soft_break().unwrap();
    direct_custom.raw_text("b: 2").unwrap();
    direct_custom.end_layout(&custom_group).unwrap();
    direct_custom.end_group().unwrap();
    assert_eq!(direct_custom.finish().unwrap(), "{ a: 1; b: 2 }");

    let direct_choice_layout =
        LayoutBlock::consistent(LayoutBreakMode::Space, "(", ")", "(", ")", Vec::new())
            .with_preferred_inner_breaks();
    let mut direct_choice = DirectAdapter::new("  ", 80);
    direct_choice
        .begin_group(LayoutGroup::IndependentBreaks)
        .unwrap();
    direct_choice.begin_layout(&direct_choice_layout).unwrap();
    direct_choice.raw_text("v").unwrap();
    direct_choice.end_layout(&direct_choice_layout).unwrap();
    direct_choice.end_group().unwrap();
    assert_eq!(direct_choice.finish().unwrap(), "(v)");

    let outer_adopt =
        LayoutBlock::consistent(LayoutBreakMode::Space, " = ", ";", " =", ";", Vec::new());
    let inner_adopt =
        LayoutBlock::consistent(LayoutBreakMode::Space, "(", ")", "(", ")", Vec::new());
    let mut direct_adopt = DirectAdapter::new("  ", 80);
    direct_adopt
        .begin_group(LayoutGroup::IndependentBreaks)
        .unwrap();
    direct_adopt.raw_text("x").unwrap();
    direct_adopt
        .begin_adopted_group(&outer_adopt, &inner_adopt)
        .unwrap();
    direct_adopt.raw_text("A | B").unwrap();
    direct_adopt
        .end_adopted_group(&outer_adopt, &inner_adopt)
        .unwrap();
    direct_adopt.end_group().unwrap();
    assert_eq!(direct_adopt.finish().unwrap(), "x = (A | B);");
}

#[test]
fn adopt_direct_child_merges_group_and_is_invariant_across_optimizations() {
    use super::layout::engine::{EngineOptions, render_with_options};
    use crate::code_node::{CoupledEdgeShape, GroupBinding};
    use crate::lang::layout::{LayoutDelimiters, coupled_with_shape, delimited_coupled};

    let make_union = |include_grandchild_obj: bool| {
        let mut nodes = vec![
            CodeNode::Literal("ShortA".to_owned()),
            CodeNode::SoftBreak,
            CodeNode::Literal("| ".to_owned()),
        ];
        if include_grandchild_obj {
            nodes.push(CodeNode::Nested(delimited_coupled(
                LayoutDelimiters::asymmetric("{ ", " }", "{", "}"),
                LayoutBreakMode::Space,
                TrailingCommaPolicy::IfBroken,
                ";",
                vec![
                    CodeNode::Literal("ok: true;".to_owned()),
                    CodeNode::SoftBreak,
                    CodeNode::Literal("count: number".to_owned()),
                ],
            )));
        } else {
            nodes.push(CodeNode::Literal("ShortB".to_owned()));
        }
        coupled_with_shape(
            LayoutDelimiters::EMPTY,
            LayoutBreakMode::Space,
            CoupledEdgeShape::InlineLeading {
                broken_leading_prefix: "| ".to_owned(),
            },
            nodes,
        )
    };

    let wrap_alias = |prefix: &str, rhs_nodes: Vec<CodeNode>| CodeBlock {
        nodes: vec![
            CodeNode::Literal(prefix.to_owned()),
            CodeNode::Layout(
                LayoutBlock::consistent(LayoutBreakMode::Space, " = ", "", " =", "", rhs_nodes)
                    .with_coupled_shape(CoupledEdgeShape::IndentedOpen {
                        broken_leading_prefix: String::new(),
                    })
                    .with_group_binding(GroupBinding::AdoptDirectChild),
            ),
            CodeNode::Literal(";".to_owned()),
        ],
    };

    // 1. Direct [Layout(Group)] child and single-layer [Nested([Layout(Group)])]
    //    child both adopt the union into the alias `=` group and match across all
    //    4 pruning x inlining combinations.
    let direct_case = wrap_alias("export type VeryLongAliasName", make_union(false).nodes);
    let nested_case = wrap_alias(
        "export type VeryLongAliasName",
        vec![CodeNode::Nested(make_union(false))],
    );
    let ts = TypeScript::new();
    for width in [80, 40] {
        let mut results = Vec::new();
        for block in [&direct_case, &nested_case] {
            for inlining in [false, true] {
                let program = compile_layout_program_with_inlining(&ts, block, width, inlining);
                for pruning in [false, true] {
                    let (out, _, _) = render_with_options(
                        &program,
                        ts.indent_unit(),
                        text_display_width(ts.indent_unit()),
                        width,
                        EngineOptions {
                            enable_pruning: pruning,
                            ..EngineOptions::default()
                        },
                    )
                    .unwrap();
                    results.push(out);
                }
            }
        }
        assert!(results.windows(2).all(|pair| pair[0] == pair[1]));
        if width == 80 {
            assert_eq!(
                results[0],
                "export type VeryLongAliasName = ShortA | ShortB;"
            );
        } else {
            assert_eq!(
                results[0],
                "export type VeryLongAliasName =\n  | ShortA\n  | ShortB;"
            );
        }
    }

    // 2. Grandchild object inside adopted union keeps its own independent GroupId.
    let with_grandchild = wrap_alias("type Result", vec![CodeNode::Nested(make_union(true))]);
    assert_eq!(
        render_block(&with_grandchild, 40),
        "type Result =\n  | ShortA\n  | { ok: true; count: number };"
    );
    assert_eq!(
        render_block(&with_grandchild, 20),
        "type Result =\n  | ShortA\n  | {\n    ok: true;\n    count: number;\n  };"
    );

    // 3. Non-adoptable child (plain literal) falls back cleanly to ordinary Group.
    let plain_rhs = wrap_alias(
        "export type VeryLongAliasName",
        vec![CodeNode::Literal("PlainType".to_owned())],
    );
    assert_eq!(
        render_block(&plain_rhs, 30),
        "export type VeryLongAliasName =\n  PlainType;"
    );

    // 4. Enclosed coupled shape with broken_leading_prefix and custom_flat_break.
    let parenthesized_union = coupled_with_shape(
        LayoutDelimiters::symmetric("(", ")"),
        LayoutBreakMode::Space,
        CoupledEdgeShape::Enclosed {
            broken_leading_prefix: "| ".to_owned(),
        },
        vec![
            CodeNode::Literal("VeryLongAlpha".to_owned()),
            CodeNode::SoftBreak,
            CodeNode::Literal("| VeryLongBeta".to_owned()),
        ],
    );
    assert_eq!(
        render_block(&parenthesized_union, 80),
        "(VeryLongAlpha | VeryLongBeta)"
    );
    assert_eq!(
        render_block(&parenthesized_union, 20),
        "(\n  | VeryLongAlpha\n  | VeryLongBeta\n)"
    );

    let no_semi_obj = CodeBlock {
        nodes: vec![CodeNode::Layout(
            LayoutBlock::consistent(
                LayoutBreakMode::Space,
                "{ ",
                " }",
                "{",
                "}",
                vec![
                    CodeNode::Literal("alpha: string".to_owned()),
                    CodeNode::SoftBreak,
                    CodeNode::Literal("beta: number".to_owned()),
                ],
            )
            .with_custom_flat_break("; ")
            .with_coupled_edges(),
        )],
    };
    assert_eq!(
        render_block(&no_semi_obj, 80),
        "{ alpha: string; beta: number }"
    );
    assert_eq!(
        render_block(&no_semi_obj, 20),
        "{\n  alpha: string\n  beta: number\n}"
    );
}

#[test]
fn ir_validator_rejects_disallowed_ops_and_cycles_in_line_suffix() {
    use super::layout::engine::render;
    use super::layout::ir::{
        CallScope, Candidate, CandidateFit, LayoutProgram, Op, OpRange, StrSlice,
    };

    let expect_disallowed_suffix_err = |program: &LayoutProgram| {
        let err = render(program, "  ", 2, 80).unwrap_err();
        assert!(
            matches!(
                err.render(),
                Some(RenderError::InternalLayoutInvariant {
                    violation: LayoutInvariantViolation::DisallowedLineSuffixOp { .. }
                })
            ),
            "expected DisallowedLineSuffixOp, got {err:?}"
        );
    };

    // Every disallowed op inside Op::LineSuffix is rejected by validate_program.
    type SuffixBodyBuilder = fn(&mut LayoutProgram) -> OpRange;
    let base_builders: [SuffixBodyBuilder; 9] = [
        |p| {
            let inner = p.push_ops([Op::Text {
                text: StrSlice::SPACE,
                width: 1,
                indent_at_line_start: true,
            }]);
            p.push_ops([Op::LineSuffix {
                range: inner,
                width_mode: ResolvedSuffixWidth::IgnoreWidth,
            }])
        },
        |p| p.push_ops([Op::LineSuffixBoundary]),
        |p| p.push_ops([Op::BreakParent]),
        |p| {
            p.push_ops([Op::SoftLine {
                flat_text: StrSlice::SPACE,
                flat_width: 1,
            }])
        },
        |p| {
            p.push_ops([Op::IndentDelta {
                delta: 1,
                conditional: false,
            }])
        },
        |p| {
            let gid = p.reserve_group();
            p.finalize_group(gid, OpRange::EMPTY, false);
            p.push_ops([Op::Group {
                id: gid,
                body: OpRange::EMPTY,
                force_break: false,
            }])
        },
        |p| {
            let gid = p.reserve_group();
            p.finalize_group(gid, OpRange::EMPTY, false);
            p.push_ops([Op::IfBreak {
                group: gid,
                broken: OpRange::EMPTY,
                flat: OpRange::EMPTY,
            }])
        },
        |p| {
            let (cs, cl) = p
                .push_candidates(&[Candidate {
                    range: OpRange::EMPTY,
                    fit: CandidateFit::Fallback,
                }])
                .unwrap();
            p.push_ops([Op::Choice { start: cs, len: cl }])
        },
        |p| {
            p.push_ops([Op::Call {
                range: OpRange::EMPTY,
                scope: CallScope::Indented {
                    extra_base_indent: 1,
                    promote_continuation: false,
                },
            }])
        },
    ];
    for build_body in base_builders {
        let mut prog = LayoutProgram::new();
        let bad = build_body(&mut prog);
        prog.root = prog.push_ops([Op::LineSuffix {
            range: bad,
            width_mode: ResolvedSuffixWidth::IgnoreWidth,
        }]);
        expect_disallowed_suffix_err(&prog);
    }

    // Shared OpRange called outside AND inside a suffix:
    // clean text range passes; range containing SoftLine is rejected inside suffix
    // even when first visited outside suffix.
    {
        let mut ok_shared = LayoutProgram::new();
        let txt = ok_shared.intern_str("ok");
        let shared = ok_shared.push_ops([Op::Text {
            text: txt,
            width: 2,
            indent_at_line_start: true,
        }]);
        let suf = ok_shared.push_ops([Op::Call {
            range: shared,
            scope: CallScope::Plain,
        }]);
        ok_shared.root = ok_shared.push_ops([
            Op::Call {
                range: shared,
                scope: CallScope::Plain,
            },
            Op::LineSuffix {
                range: suf,
                width_mode: ResolvedSuffixWidth::IgnoreWidth,
            },
        ]);
        assert_eq!(render(&ok_shared, "  ", 2, 80).unwrap(), "okok");
    }
    {
        let mut bad_shared = LayoutProgram::new();
        let shared = bad_shared.push_ops([Op::SoftLine {
            flat_text: StrSlice::SPACE,
            flat_width: 1,
        }]);
        let suf = bad_shared.push_ops([Op::Call {
            range: shared,
            scope: CallScope::Plain,
        }]);
        bad_shared.root = bad_shared.push_ops([
            Op::Call {
                range: shared,
                scope: CallScope::Plain,
            },
            Op::LineSuffix {
                range: suf,
                width_mode: ResolvedSuffixWidth::IgnoreWidth,
            },
        ]);
        expect_disallowed_suffix_err(&bad_shared);
    }

    // Nested LineSuffix inside an unselected Op::IfBreak branch is still rejected.
    {
        let mut unselected = LayoutProgram::new();
        let gid = unselected.reserve_group();
        let leaf = unselected.push_ops([Op::Text {
            text: StrSlice::SPACE,
            width: 1,
            indent_at_line_start: true,
        }]);
        let inner_suf = unselected.push_ops([Op::LineSuffix {
            range: leaf,
            width_mode: ResolvedSuffixWidth::IgnoreWidth,
        }]);
        let outer_suf = unselected.push_ops([Op::LineSuffix {
            range: inner_suf,
            width_mode: ResolvedSuffixWidth::IgnoreWidth,
        }]);
        let body = unselected.push_ops([Op::IfBreak {
            group: gid,
            broken: outer_suf,
            flat: leaf,
        }]);
        unselected.finalize_group(gid, body, false);
        unselected.root = unselected.push_ops([Op::Group {
            id: gid,
            body,
            force_break: false,
        }]);
        expect_disallowed_suffix_err(&unselected);
    }

    // Call cycle reached through Op::LineSuffix is rejected with CyclicCallGraph.
    {
        let mut cyclic = LayoutProgram::new();
        let (a, _) = cyclic.push_cyclic_call_pair_for_test();
        cyclic.root = cyclic.push_ops([Op::LineSuffix {
            range: a,
            width_mode: ResolvedSuffixWidth::IgnoreWidth,
        }]);
        let err = render(&cyclic, "  ", 2, 80).unwrap_err();
        assert!(matches!(
            err.render(),
            Some(RenderError::InternalLayoutInvariant {
                violation: LayoutInvariantViolation::CyclicCallGraph { .. }
            })
        ));
    }

    // Op::Choice shape validation rejects empty, premature-Fallback, non-Fallback-final,
    // and out-of-bounds candidate slices in both push_candidates and validate_program.
    {
        let mut p = LayoutProgram::new();
        assert_eq!(
            p.push_candidates(&[]),
            Err(RenderError::InternalLayoutInvariant {
                violation: LayoutInvariantViolation::MalformedChoice { start: 0, len: 0 },
            }
            .into())
        );
        assert_eq!(
            p.push_candidates(&[Candidate {
                range: OpRange::EMPTY,
                fit: CandidateFit::Flat,
            }]),
            Err(RenderError::InternalLayoutInvariant {
                violation: LayoutInvariantViolation::MalformedChoice { start: 0, len: 1 },
            }
            .into())
        );
        assert_eq!(
            p.push_candidates(&[
                Candidate {
                    range: OpRange::EMPTY,
                    fit: CandidateFit::Fallback,
                },
                Candidate {
                    range: OpRange::EMPTY,
                    fit: CandidateFit::Fallback,
                },
            ]),
            Err(RenderError::InternalLayoutInvariant {
                violation: LayoutInvariantViolation::MalformedChoice { start: 0, len: 2 },
            }
            .into())
        );

        // validate_program rejects raw out-of-bounds and zero-length Op::Choice ops.
        let mut empty_choice_prog = LayoutProgram::new();
        empty_choice_prog.root = empty_choice_prog.push_ops([Op::Choice { start: 0, len: 0 }]);
        assert_eq!(
            render(&empty_choice_prog, "  ", 2, 80),
            Err(RenderError::InternalLayoutInvariant {
                violation: LayoutInvariantViolation::MalformedChoice { start: 0, len: 0 },
            }
            .into())
        );
        let mut oob_choice_prog = LayoutProgram::new();
        oob_choice_prog.root = oob_choice_prog.push_ops([Op::Choice { start: 0, len: 3 }]);
        assert_eq!(
            render(&oob_choice_prog, "  ", 2, 80),
            Err(RenderError::InternalLayoutInvariant {
                violation: LayoutInvariantViolation::MalformedChoice { start: 0, len: 3 },
            }
            .into())
        );
    }
}

#[test]
fn python_field_pragma_handles_both_comment_and_line_suffix_entries() {
    use crate::code_node::{SuffixBreakPolicy, SuffixWidthMode};
    use crate::lang::layout::{
        ChoiceSuffixBreak, LayoutDelimiters, line_suffix, prefer_inner_choice,
    };
    use crate::lang::python::Python;
    use crate::spec::field_spec::FieldSpec;
    use crate::spec::modifiers::TypeKind;
    use crate::spec::type_spec::TypeSpec;

    let build_field_file = |init: CodeBlock| {
        let field = FieldSpec::builder("value", TypeName::primitive("str"))
            .initializer(init)
            .build()
            .unwrap();
        let ty = TypeSpec::builder("Model", TypeKind::Class)
            .add_field(field)
            .build()
            .unwrap();
        FileSpec::builder_with("model.py", Python::new())
            .add_type(ty)
            .build()
            .unwrap()
    };

    // 1. Legacy CodeBlockBuilder::add_comment pragma entry.
    let mut legacy_init = CodeBlock::builder();
    legacy_init.add("\"a_long_string_value\"  ", ());
    legacy_init.add_comment("type: ignore");
    let legacy_file = build_field_file(legacy_init.build().unwrap());
    let legacy_wide = legacy_file.render(45).unwrap();
    assert!(
        legacy_wide.contains("    value: str = \"a_long_string_value\"  # type: ignore\n"),
        "{legacy_wide}"
    );

    // 2. Declarative Nested(Layout(LineSuffix(FromCommentLayout))) pragma entry
    //    behaves identically: pragma ignores width (WidthOpaque) while an
    //    ordinary comment of the same length triggers width-aware wrapping (WidthAware).
    let suffix_pragma_init = CodeBlock {
        nodes: vec![
            CodeNode::Literal("\"a_long_string_value\"".to_owned()),
            CodeNode::Nested(line_suffix(
                SuffixWidthMode::FromCommentLayout,
                SuffixBreakPolicy::KeepParent,
                vec![
                    CodeNode::Literal("  ".to_owned()),
                    CodeNode::Comment("type: ignore".to_owned()),
                ],
            )),
        ],
    };
    let suffix_ordinary_init = CodeBlock {
        nodes: vec![
            CodeNode::Literal("\"a_long_string_value\"".to_owned()),
            CodeNode::Nested(line_suffix(
                SuffixWidthMode::FromCommentLayout,
                SuffixBreakPolicy::KeepParent,
                vec![
                    CodeNode::Literal("  ".to_owned()),
                    CodeNode::Comment("regular note".to_owned()),
                ],
            )),
        ],
    };
    let pragma_out = build_field_file(suffix_pragma_init).render(45).unwrap();
    let ordinary_out = build_field_file(suffix_ordinary_init).render(45).unwrap();
    assert_eq!(pragma_out, legacy_wide);
    assert!(
        ordinary_out.contains(
            "    value: str = (\n        \"a_long_string_value\"  # regular note\n    )\n"
        ),
        "{ordinary_out}"
    );

    // Narrower width wraps value into parens while keeping pragma on closing `)` line.
    let pragma_narrow = build_field_file(CodeBlock {
        nodes: vec![
            CodeNode::Literal("\"a_long_string_value\"".to_owned()),
            CodeNode::Nested(line_suffix(
                SuffixWidthMode::FromCommentLayout,
                SuffixBreakPolicy::KeepParent,
                vec![
                    CodeNode::Literal("  ".to_owned()),
                    CodeNode::Comment("type: ignore".to_owned()),
                ],
            )),
        ],
    })
    .render(35)
    .unwrap();
    assert!(
        pragma_narrow.contains(
            "    value: str = (\n        \"a_long_string_value\"\n    )  # type: ignore\n"
        ),
        "{pragma_narrow}"
    );

    // 3. Explicit MeasureWidth and multi-comment FromCommentLayout (starting with
    //    WidthAware comment) measure even a pragma comment's display width, matching
    //    SuffixWidthMode rather than zeroing width via CommentLayout::WidthOpaque.
    let py = Python::new();
    let imports = ImportGroup::new();
    let measured_pragma = prefer_inner_choice(
        LayoutDelimiters::asymmetric("x = ", "", "x = (", ")"),
        ChoiceSuffixBreak::SameLine,
        None,
        LayoutBreakMode::Space,
        vec![
            CodeNode::Literal("val".to_owned()),
            CodeNode::Nested(line_suffix(
                SuffixWidthMode::MeasureWidth,
                SuffixBreakPolicy::KeepParent,
                vec![
                    CodeNode::Literal("  ".to_owned()),
                    CodeNode::Comment("type: ignore".to_owned()),
                ],
            )),
        ],
    );
    // `x = val  # type: ignore` is 23 cols (> 18), so MeasureWidth forces wrapping;
    // with ChoiceSuffixBreak::SameLine, `)` stays on the same line and the deferred
    // line suffix flushes after `)` at EOF.
    assert_eq!(
        CodeRenderer::new(&py, &imports, 18)
            .render(&measured_pragma)
            .unwrap(),
        "x = (\n    val)  # type: ignore"
    );

    let multi_comment_from_layout = prefer_inner_choice(
        LayoutDelimiters::asymmetric("x = ", "", "x = (", ")"),
        ChoiceSuffixBreak::NewLine,
        None,
        LayoutBreakMode::Space,
        vec![
            CodeNode::Literal("v".to_owned()),
            CodeNode::Nested(line_suffix(
                SuffixWidthMode::FromCommentLayout,
                SuffixBreakPolicy::KeepParent,
                vec![
                    CodeNode::Literal("  ".to_owned()),
                    CodeNode::Comment("ok".to_owned()),
                    CodeNode::Literal(" ".to_owned()),
                    CodeNode::Comment("type: ignore".to_owned()),
                ],
            )),
        ],
    );
    // First comment (`# ok`) is WidthAware -> whole suffix resolves to MeasureWidth,
    // so `x = v  # ok # type: ignore` (26 cols > 18) triggers wrapping.
    assert_eq!(
        CodeRenderer::new(&py, &imports, 18)
            .render(&multi_comment_from_layout)
            .unwrap(),
        "x = (\n    v  # ok # type: ignore\n)"
    );
}

#[test]
fn adopted_enclosed_group_with_tail_couples_flat_probe_and_stays_symmetric() {
    use crate::code_node::{
        CoupledEdgeShape, GroupBinding, LayoutBlock, LayoutBreakMode, SuffixBreakPolicy,
        SuffixWidthMode, TrailingCommaPolicy,
    };
    use crate::lang::layout::line_suffix;
    use crate::lang::typescript::TypeScript;

    let build_signature = |leading_prefix: &str,
                           inner_nodes: Vec<CodeNode>,
                           tail_nodes: Vec<CodeNode>| {
        let inner =
            LayoutBlock::consistent(LayoutBreakMode::Space, "(", ")", "(", ")", inner_nodes)
                .with_coupled_shape(CoupledEdgeShape::Enclosed {
                    broken_leading_prefix: leading_prefix.to_owned(),
                })
                .with_trailing_separator(TrailingCommaPolicy::IfBroken, ",");
        let mut outer_nodes = vec![CodeNode::Layout(inner)];
        outer_nodes.extend(tail_nodes);
        CodeBlock {
            nodes: vec![
                CodeNode::Literal("fn".to_owned()),
                CodeNode::Layout(
                    LayoutBlock::consistent(LayoutBreakMode::Space, "", "", "", "", outer_nodes)
                        .with_group_binding(GroupBinding::AdoptDirectChild),
                ),
            ],
        }
    };

    let union_tail = vec![CodeNode::Layout(
        LayoutBlock::consistent(
            LayoutBreakMode::Space,
            ": ",
            "",
            ":",
            "",
            vec![
                CodeNode::Literal("AlphaType".to_owned()),
                CodeNode::SoftBreak,
                CodeNode::Literal("| BetaType".to_owned()),
            ],
        )
        .with_coupled_shape(CoupledEdgeShape::IndentedOpen {
            broken_leading_prefix: "| ".to_owned(),
        }),
    )];
    let block = build_signature(
        "",
        vec![CodeNode::Literal("id: string".to_owned())],
        union_tail.clone(),
    );

    let ts = TypeScript::new();
    let imports = ImportGroup::new();
    // Wide: whole signature stays flat.
    assert_eq!(
        CodeRenderer::new(&ts, &imports, 60).render(&block).unwrap(),
        "fn(id: string): AlphaType | BetaType"
    );
    // Medium: outer adopts tail into flat probe, breaks `(id: string,)` first,
    // leaving `: AlphaType | BetaType` flat on the closing `)` line.
    assert_eq!(
        CodeRenderer::new(&ts, &imports, 30).render(&block).unwrap(),
        "fn(\n  id: string,\n): AlphaType | BetaType"
    );
    // Narrow: both `(id: string,)` and the union tail break independently.
    assert_eq!(
        CodeRenderer::new(&ts, &imports, 18).render(&block).unwrap(),
        "fn(\n  id: string,\n):\n  | AlphaType\n  | BetaType"
    );

    // Pruning x inlining equivalence across all 4 combinations.
    for enable_group_inlining in [false, true] {
        for enable_pruning in [false, true] {
            let mut adapter =
                LayoutAdapter::new("  ", 30).with_group_inlining(enable_group_inlining);
            let renderer = CodeRenderer::new(&ts, &imports, 30);
            adapter.begin_group(LayoutGroup::IndependentBreaks).unwrap();
            renderer.walk_nodes(&block.nodes, &mut adapter).unwrap();
            adapter.end_group().unwrap();
            let program = adapter.compile_program().unwrap();
            let options = layout::engine::EngineOptions {
                enable_pruning,
                ..layout::engine::EngineOptions::default()
            };
            let (out, _, _) =
                layout::engine::render_with_options(&program, "  ", 2, 30, options).unwrap();
            assert_eq!(out, "fn(\n  id: string,\n): AlphaType | BetaType");
        }
    }

    // Broken leading prefix inside an adopted enclosed inner group works cleanly.
    let prefixed = build_signature(
        "> ",
        vec![CodeNode::Literal("x".to_owned())],
        vec![CodeNode::Literal(": R".to_owned())],
    );
    assert_eq!(
        CodeRenderer::new(&ts, &imports, 6)
            .render(&prefixed)
            .unwrap(),
        "fn(\n  > x,\n): R"
    );

    // Break-propagating LineSuffix inside the tail forces the adopted outer group to break.
    let comment_in_tail = build_signature(
        "",
        vec![CodeNode::Literal("x".to_owned())],
        vec![
            CodeNode::Literal(": R".to_owned()),
            CodeNode::Nested(line_suffix(
                SuffixWidthMode::IgnoreWidth,
                SuffixBreakPolicy::BreakParent,
                vec![CodeNode::Literal(" // break".to_owned())],
            )),
        ],
    );
    assert_eq!(
        CodeRenderer::new(&ts, &imports, 80)
            .render(&comment_in_tail)
            .unwrap(),
        "fn(\n  x,\n): R // break"
    );

    // DirectAdapter walks adopted enclosed + tail cleanly in flat mode.
    let mut direct = DirectAdapter::new("  ", 80);
    let renderer = CodeRenderer::new(&ts, &imports, 80);
    direct.begin_group(LayoutGroup::IndependentBreaks).unwrap();
    renderer.walk_nodes(&block.nodes, &mut direct).unwrap();
    direct.end_group().unwrap();
    assert_eq!(
        direct.finish().unwrap(),
        "fn(id: string): AlphaType | BetaType"
    );

    // Non-empty outer delimiters do not take the adopted-tail shortcut and fall back cleanly.
    let non_empty_outer = CodeBlock {
        nodes: vec![CodeNode::Layout(
            LayoutBlock::consistent(
                LayoutBreakMode::Space,
                "[",
                "]",
                "[",
                "]",
                vec![
                    CodeNode::Layout(
                        LayoutBlock::consistent(
                            LayoutBreakMode::Space,
                            "(",
                            ")",
                            "(",
                            ")",
                            vec![CodeNode::Literal("x".to_owned())],
                        )
                        .with_coupled_edges(),
                    ),
                    CodeNode::Literal(": R".to_owned()),
                ],
            )
            .with_group_binding(GroupBinding::AdoptDirectChild),
        )],
    };
    assert_eq!(
        CodeRenderer::new(&ts, &imports, 80)
            .render(&non_empty_outer)
            .unwrap(),
        "[(x): R]"
    );

    // Unbalanced indent inside adopted tail fails closed on both LayoutAdapter and DirectAdapter.
    let unbalanced_tail = build_signature(
        "",
        vec![CodeNode::Literal("x".to_owned())],
        vec![CodeNode::Indent, CodeNode::Literal(": R".to_owned())],
    );
    let mut layout_bad = LayoutAdapter::new("  ", 80);
    layout_bad
        .begin_group(LayoutGroup::IndependentBreaks)
        .unwrap();
    assert!(matches!(
        renderer.walk_nodes(&unbalanced_tail.nodes, &mut layout_bad),
        Err(SigilStitchError::Render {
            source: RenderError::UnbalancedLayoutIndent {
                path: RenderPath::Layout
            }
        })
    ));

    let mut direct_bad = DirectAdapter::new("  ", 80);
    direct_bad
        .begin_group(LayoutGroup::IndependentBreaks)
        .unwrap();
    assert!(matches!(
        renderer.walk_nodes(&unbalanced_tail.nodes, &mut direct_bad),
        Err(SigilStitchError::Render {
            source: RenderError::UnbalancedLayoutIndent {
                path: RenderPath::Direct
            }
        })
    ));

    // DirectAdapter fails closed on mismatched recipe in begin_adopted_tail/end_adopted_tail.
    let choice_layout = LayoutBlock::choice(
        crate::code_node::ChoiceRecipe::new(
            LayoutBreakMode::Space,
            false,
            vec![crate::code_node::LeadingCandidateTemplate {
                fit: crate::code_node::LeadingCandidateFit::Flat,
                prefix: String::new(),
                suffix: String::new(),
                edge_wrap: crate::code_node::CandidateEdgeWrap::None,
                trailing_separator: None,
            }],
            crate::code_node::FallbackTemplate {
                prefix: String::new(),
                suffix: String::new(),
                edge_wrap: crate::code_node::CandidateEdgeWrap::None,
                trailing_separator: None,
            },
        ),
        vec![CodeNode::Literal("x".to_owned())],
    );
    let mut direct_mismatch = DirectAdapter::new("  ", 80);
    direct_mismatch
        .begin_group(LayoutGroup::IndependentBreaks)
        .unwrap();
    assert!(matches!(
        direct_mismatch.begin_adopted_tail(&choice_layout, &choice_layout),
        Err(SigilStitchError::Render {
            source: RenderError::UnmatchedLayoutEnd {
                path: RenderPath::Direct
            }
        })
    ));
    assert!(matches!(
        direct_mismatch.end_adopted_tail(&choice_layout),
        Err(SigilStitchError::Render {
            source: RenderError::UnmatchedLayoutEnd {
                path: RenderPath::Direct
            }
        })
    ));

    // LayoutAdapter::end_layout rejects an open AdoptedTail frame instead of popping it.
    let inner_group = LayoutBlock::consistent(
        LayoutBreakMode::Space,
        "(",
        ")",
        "(",
        ")",
        vec![CodeNode::Literal("x".to_owned())],
    )
    .with_coupled_edges();
    let outer_group = LayoutBlock::consistent(
        LayoutBreakMode::Space,
        "",
        "",
        "",
        "",
        vec![CodeNode::Layout(inner_group.clone())],
    )
    .with_group_binding(GroupBinding::AdoptDirectChild);
    let mut layout_mismatch = LayoutAdapter::new("  ", 80);
    layout_mismatch
        .begin_group(LayoutGroup::IndependentBreaks)
        .unwrap();
    layout_mismatch
        .begin_adopted_group(&outer_group, &inner_group)
        .unwrap();
    layout_mismatch
        .begin_adopted_tail(&outer_group, &inner_group)
        .unwrap();
    assert!(matches!(
        layout_mismatch.end_layout(&outer_group),
        Err(SigilStitchError::Render {
            source: RenderError::UnmatchedLayoutEnd {
                path: RenderPath::Layout
            }
        })
    ));
}

#[test]
fn adaptive_first_line_commits_on_first_break_and_respects_outer_all_lines_checkpoint() {
    use crate::lang::layout::{
        ChoiceSuffixBreak, LayoutDelimiters, delimited_coupled, prefer_inner_choice,
        prefer_inner_choice_first_line,
    };
    use crate::lang::typescript::TypeScript;

    let ts = TypeScript::new();
    let imports = ImportGroup::new();

    // Inner object has an over-width member line (62 cols > 50) while line 1
    // (`export type Subject = {`, 23 cols) fits. AdaptiveFirstLine commits on
    // line 1's break instead of rolling back after `=`.
    let inner_obj = delimited_coupled(
        LayoutDelimiters::asymmetric("{ ", " }", "{", "}"),
        LayoutBreakMode::Space,
        TrailingCommaPolicy::IfBroken,
        ";",
        vec![CodeNode::Literal(
            "veryLongResponseStatusFieldName: VeryLongStatusLiteralUnion".to_owned(),
        )],
    );
    let alias = CodeBlock {
        nodes: vec![
            CodeNode::Literal("export type Subject".to_owned()),
            CodeNode::Nested(prefer_inner_choice_first_line(
                LayoutDelimiters::asymmetric(" = ", "", " =", ""),
                ChoiceSuffixBreak::SameLine,
                None,
                LayoutBreakMode::Space,
                inner_obj.nodes.clone(),
            )),
            CodeNode::Literal(";".to_owned()),
        ],
    };
    assert_eq!(
        CodeRenderer::new(&ts, &imports, 50).render(&alias).unwrap(),
        "export type Subject = {\n  veryLongResponseStatusFieldName: VeryLongStatusLiteralUnion;\n};"
    );
    // When line 1 itself overflows (`export type Subject = {`, 23 > 20), it still rolls back.
    assert_eq!(
        CodeRenderer::new(&ts, &imports, 20).render(&alias).unwrap(),
        "export type Subject =\n  {\n    veryLongResponseStatusFieldName: VeryLongStatusLiteralUnion;\n  };"
    );

    // Nested AdaptiveFirstLine inside an outer Adaptive (AllLines): when the
    // inner FirstLine commits on line 1 and line 2 overflows, the outer AllLines
    // checkpoint still rolls back cleanly without corrupting the command stack.
    let nested = prefer_inner_choice(
        LayoutDelimiters::asymmetric("outer(", ")", "outer(", ")"),
        ChoiceSuffixBreak::NewLine,
        None,
        LayoutBreakMode::Space,
        vec![CodeNode::Nested(prefer_inner_choice_first_line(
            LayoutDelimiters::asymmetric("lhs = ", "", "lhs =", ""),
            ChoiceSuffixBreak::SameLine,
            None,
            LayoutBreakMode::Space,
            inner_obj.nodes,
        ))],
    );
    let rendered = CodeRenderer::new(&ts, &imports, 50)
        .render(&nested)
        .unwrap();
    assert_eq!(
        rendered,
        "outer(\n  lhs = {\n    veryLongResponseStatusFieldName: VeryLongStatusLiteralUnion;\n  }\n)"
    );
}

#[test]
fn hanging_continuation_stays_symmetric_across_direct_and_layout_adapters() {
    use crate::code_node::{CoupledEdgeShape, GroupBinding, LayoutBlock, LayoutBreakMode};
    use crate::lang::layout::coupled_with_shape;
    use crate::lang::typescript::TypeScript;

    let ts = TypeScript::new();
    let imports = ImportGroup::new();
    let renderer = CodeRenderer::new(&ts, &imports, 15);

    let hanging = coupled_with_shape(
        crate::lang::layout::LayoutDelimiters::EMPTY,
        LayoutBreakMode::Space,
        CoupledEdgeShape::HangingContinuation,
        vec![
            CodeNode::Nested(CodeBlock::of("AlphaItem", ()).unwrap()),
            CodeNode::SoftBreak,
            CodeNode::Literal("| ".to_owned()),
            CodeNode::Indent,
            CodeNode::Literal("BetaItem".to_owned()),
            CodeNode::Dedent,
        ],
    );

    // Standalone: first item stays inline, continuation indents +1.
    assert_eq!(
        renderer.render(&hanging).unwrap(),
        "AlphaItem\n  | BetaItem"
    );

    // Adopted by IndentedOpen: both items align at +1 with leading `| `.
    let adopted = CodeBlock {
        nodes: vec![
            CodeNode::Literal("type T".to_owned()),
            CodeNode::Layout(
                LayoutBlock::consistent(
                    LayoutBreakMode::Space,
                    " = ",
                    "",
                    " =",
                    "",
                    hanging.nodes.clone(),
                )
                .with_coupled_shape(CoupledEdgeShape::IndentedOpen {
                    broken_leading_prefix: "| ".to_owned(),
                })
                .with_group_binding(GroupBinding::AdoptDirectChild),
            ),
        ],
    };
    assert_eq!(
        renderer.render(&adopted).unwrap(),
        "type T =\n  | AlphaItem\n  | BetaItem"
    );

    // DirectAdapter walks both standalone and adopted hanging continuations flat.
    for (block, expected) in [
        (&hanging, "AlphaItem | BetaItem"),
        (&adopted, "type T = AlphaItem | BetaItem"),
    ] {
        let mut direct = DirectAdapter::new("  ", 80);
        direct.begin_group(LayoutGroup::IndependentBreaks).unwrap();
        renderer.walk_nodes(&block.nodes, &mut direct).unwrap();
        direct.end_group().unwrap();
        assert_eq!(direct.finish().unwrap(), expected);
    }
}

fn assert_optimization_equivalent(lang: &dyn RendererLang, block: &CodeBlock, width: usize) {
    use super::layout::engine::{EngineOptions, render_with_options};

    let mut results = Vec::new();
    for enable_group_inlining in [false, true] {
        let program =
            compile_layout_program_with_inlining(lang, block, width, enable_group_inlining);
        for enable_pruning in [false, true] {
            let (out, stats, _) = render_with_options(
                &program,
                lang.indent_unit(),
                text_display_width(lang.indent_unit()),
                width,
                EngineOptions {
                    enable_pruning,
                    ..EngineOptions::default()
                },
            )
            .unwrap();
            results.push((out, stats.rollbacks));
        }
    }
    assert!(
        results.windows(2).all(|pair| pair[0] == pair[1]),
        "width={width} results={results:?}"
    );
}

#[test]
fn all_lines_flat_validates_every_line_with_dynamic_groups_and_stays_optimization_invariant() {
    use super::layout::engine::{EngineOptions, render_with_options};
    use crate::code_node::{
        CandidateEdgeWrap, FallbackTemplate, LayoutForceBreak, LeadingCandidateFit,
        LeadingCandidateTemplate, SuffixBreakPolicy, SuffixWidthMode,
    };
    use crate::lang::layout::{
        LayoutDelimiters, delimited_coupled, line_suffix, line_suffix_boundary, ordered_choice,
    };
    use crate::lang::rust::Rust;

    let rust = Rust::new();
    let imports = ImportGroup::new();

    let inner_map = CodeBlock {
        nodes: vec![
            CodeNode::Literal("HashMap".to_owned()),
            CodeNode::Nested(delimited_coupled(
                LayoutDelimiters::symmetric("<", ">"),
                LayoutBreakMode::Space,
                TrailingCommaPolicy::IfBroken,
                ",",
                vec![
                    CodeNode::Literal("VeryLongKeyName".to_owned()),
                    CodeNode::Literal(",".to_owned()),
                    CodeNode::SoftBreak,
                    CodeNode::Literal("VeryLongValueName".to_owned()),
                ],
            )),
        ],
    };

    let make_alias = |lhs: &str| CodeBlock {
        nodes: vec![
            CodeNode::Literal(lhs.to_owned()),
            CodeNode::Nested(ordered_choice(
                LayoutBreakMode::Space,
                LayoutForceBreak::Automatic,
                vec![
                    LeadingCandidateTemplate {
                        fit: LeadingCandidateFit::Flat,
                        prefix: " = ".to_owned(),
                        suffix: String::new(),
                        edge_wrap: CandidateEdgeWrap::None,
                        trailing_separator: None,
                    },
                    LeadingCandidateTemplate {
                        fit: LeadingCandidateFit::AllLinesFlat,
                        prefix: " =".to_owned(),
                        suffix: String::new(),
                        edge_wrap: CandidateEdgeWrap::HardLineIndented {
                            extra_indent: 1,
                            break_before_suffix: false,
                        },
                        trailing_separator: None,
                    },
                    LeadingCandidateTemplate {
                        fit: LeadingCandidateFit::AdaptiveFirstLine {
                            flat_body_soft_breaks: true,
                        },
                        prefix: " = ".to_owned(),
                        suffix: String::new(),
                        edge_wrap: CandidateEdgeWrap::None,
                        trailing_separator: None,
                    },
                ],
                FallbackTemplate {
                    prefix: " =".to_owned(),
                    suffix: String::new(),
                    edge_wrap: CandidateEdgeWrap::HardLineIndented {
                        extra_indent: 1,
                        break_before_suffix: false,
                    },
                    trailing_separator: None,
                },
                inner_map.nodes.clone(),
            )),
            CodeNode::Literal(";".to_owned()),
        ],
    };

    let medium = make_alias("pub type MediumAliasName");
    let very_long = make_alias("pub type VeryLongAliasNameHere");

    // Width 80: Flat candidate wins.
    assert_eq!(
        CodeRenderer::new(&rust, &imports, 80)
            .render(&medium)
            .unwrap(),
        "pub type MediumAliasName = HashMap<VeryLongKeyName, VeryLongValueName>;"
    );
    // Width 60: AllLinesFlat wins with zero adaptive rollbacks (dynamic HashMap stays flat!).
    let program_60 = compile_layout_program_with_inlining(&rust, &medium, 60, true);
    let (rendered_60, stats_60, _) = render_with_options(
        &program_60,
        rust.indent_unit(),
        text_display_width(rust.indent_unit()),
        60,
        EngineOptions::default(),
    )
    .unwrap();
    assert_eq!(
        rendered_60,
        "pub type MediumAliasName =\n    HashMap<VeryLongKeyName, VeryLongValueName>;"
    );
    assert_eq!(stats_60.rollbacks, 0);
    assert_eq!(stats_60.adaptive_attempts, 0);

    // Width 40, short LHS: AllLinesFlat overflows line 2, AdaptiveFirstLine hugs `= HashMap<`.
    assert_eq!(
        CodeRenderer::new(&rust, &imports, 40)
            .render(&medium)
            .unwrap(),
        "pub type MediumAliasName = HashMap<\n    VeryLongKeyName,\n    VeryLongValueName,\n>;"
    );
    // Width 40, long LHS: line 1 `pub type VeryLongAliasNameHere = HashMap<` > 40 -> Fallback.
    assert_eq!(
        CodeRenderer::new(&rust, &imports, 40)
            .render(&very_long)
            .unwrap(),
        "pub type VeryLongAliasNameHere =\n    HashMap<\n        VeryLongKeyName,\n        VeryLongValueName,\n    >;"
    );

    // Optimization equivalence across all 4 (pruning x inlining) combinations.
    for width in [40, 60, 80] {
        for block in [&medium, &very_long] {
            assert_optimization_equivalent(&rust, block, width);
        }
    }

    // DirectAdapter parity for AllLinesFlat with CandidateEdgeWrap::None and HardLineIndented.
    let renderer = CodeRenderer::new(&rust, &imports, 80);
    for (edge_wrap, expected) in [
        (CandidateEdgeWrap::None, "head\n    body;"),
        (
            CandidateEdgeWrap::HardLineIndented {
                extra_indent: 1,
                break_before_suffix: false,
            },
            "head\n    body;",
        ),
        (
            CandidateEdgeWrap::HardLineIndented {
                extra_indent: 1,
                break_before_suffix: true,
            },
            "head\n    body\n;",
        ),
    ] {
        let prefix = if matches!(edge_wrap, CandidateEdgeWrap::None) {
            "head\n    "
        } else {
            "head"
        };
        let choice_block = ordered_choice(
            LayoutBreakMode::Space,
            LayoutForceBreak::Automatic,
            vec![LeadingCandidateTemplate {
                fit: LeadingCandidateFit::AllLinesFlat,
                prefix: prefix.to_owned(),
                suffix: ";".to_owned(),
                edge_wrap,
                trailing_separator: None,
            }],
            FallbackTemplate {
                prefix: "fallback".to_owned(),
                suffix: ";".to_owned(),
                edge_wrap: CandidateEdgeWrap::None,
                trailing_separator: None,
            },
            vec![CodeNode::Literal("body".to_owned())],
        );
        let mut direct = DirectAdapter::new("    ", 80);
        direct.begin_group(LayoutGroup::IndependentBreaks).unwrap();
        renderer
            .walk_nodes(&choice_block.nodes, &mut direct)
            .unwrap();
        direct.end_group().unwrap();
        assert_eq!(direct.finish().unwrap(), expected);
        assert_eq!(renderer.render(&choice_block).unwrap(), expected);
    }

    // AllLinesFlat with BreakParent inside body rejects AllLinesFlat and falls back.
    let with_break_parent = ordered_choice(
        LayoutBreakMode::Space,
        LayoutForceBreak::Automatic,
        vec![LeadingCandidateTemplate {
            fit: LeadingCandidateFit::AllLinesFlat,
            prefix: "flat:".to_owned(),
            suffix: String::new(),
            edge_wrap: CandidateEdgeWrap::HardLineIndented {
                extra_indent: 1,
                break_before_suffix: false,
            },
            trailing_separator: None,
        }],
        FallbackTemplate {
            prefix: "fallback:".to_owned(),
            suffix: String::new(),
            edge_wrap: CandidateEdgeWrap::HardLineIndented {
                extra_indent: 1,
                break_before_suffix: false,
            },
            trailing_separator: None,
        },
        vec![
            CodeNode::Literal("item".to_owned()),
            CodeNode::Nested(line_suffix(
                SuffixWidthMode::IgnoreWidth,
                SuffixBreakPolicy::BreakParent,
                vec![CodeNode::Comment("note".to_owned())],
            )),
        ],
    );
    assert_eq!(
        CodeRenderer::new(&rust, &imports, 80)
            .render(&with_break_parent)
            .unwrap(),
        "fallback:\n    item// note"
    );

    // AllLinesFlat with pending MeasureWidth suffix flushed at LineSuffixBoundary checks both lines.
    let with_boundary = ordered_choice(
        LayoutBreakMode::Space,
        LayoutForceBreak::Automatic,
        vec![LeadingCandidateTemplate {
            fit: LeadingCandidateFit::AllLinesFlat,
            prefix: "ok:".to_owned(),
            suffix: String::new(),
            edge_wrap: CandidateEdgeWrap::None,
            trailing_separator: None,
        }],
        FallbackTemplate {
            prefix: "fb:".to_owned(),
            suffix: String::new(),
            edge_wrap: CandidateEdgeWrap::None,
            trailing_separator: None,
        },
        vec![
            CodeNode::Literal("a".to_owned()),
            CodeNode::Nested(line_suffix(
                SuffixWidthMode::MeasureWidth,
                SuffixBreakPolicy::KeepParent,
                vec![CodeNode::Comment("12345".to_owned())],
            )),
            CodeNode::Nested(line_suffix_boundary()),
            CodeNode::Literal("tail".to_owned()),
        ],
    );
    // `ok:a// 12345` is 12 cols, `tail` is 4 cols -> fits at 12, overflows at 11.
    assert_eq!(
        CodeRenderer::new(&rust, &imports, 12)
            .render(&with_boundary)
            .unwrap(),
        "ok:a// 12345\ntail"
    );
    assert_eq!(
        CodeRenderer::new(&rust, &imports, 11)
            .render(&with_boundary)
            .unwrap(),
        "fb:a// 12345\ntail"
    );
}

#[test]
fn cascade_break_to_tail_forces_tail_only_when_first_group_breaks_and_matches_direct() {
    use crate::code_node::{GroupBinding, LayoutBlock};
    use crate::lang::layout::{LayoutDelimiters, delimited_coupled};
    use crate::lang::rust::Rust;

    let rust = Rust::new();
    let imports = ImportGroup::new();

    let first = delimited_coupled(
        LayoutDelimiters::symmetric("<", ">"),
        LayoutBreakMode::Space,
        TrailingCommaPolicy::IfBroken,
        ",",
        vec![
            CodeNode::Literal("FirstBound".to_owned()),
            CodeNode::Literal(",".to_owned()),
            CodeNode::SoftBreak,
            CodeNode::Literal("SecondBound".to_owned()),
        ],
    );
    let second = delimited_coupled(
        LayoutDelimiters::symmetric("(", ")"),
        LayoutBreakMode::Space,
        TrailingCommaPolicy::IfBroken,
        ",",
        vec![
            CodeNode::Literal("x: i32".to_owned()),
            CodeNode::Literal(",".to_owned()),
            CodeNode::SoftBreak,
            CodeNode::Literal("y: i32".to_owned()),
        ],
    );
    let mut combined = first.nodes;
    combined.extend(second.nodes);
    let cascaded = CodeBlock {
        nodes: vec![
            CodeNode::Literal("fn f".to_owned()),
            CodeNode::Layout(
                LayoutBlock::consistent(LayoutBreakMode::Space, "", "", "", "", combined)
                    .with_group_binding(GroupBinding::CascadeBreakToTail),
            ),
        ],
    };

    // Width 80: both stay flat.
    assert_eq!(
        CodeRenderer::new(&rust, &imports, 80)
            .render(&cascaded)
            .unwrap(),
        "fn f<FirstBound, SecondBound>(x: i32, y: i32)"
    );
    // Width 35: `fn f<FirstBound, SecondBound>(` (30 cols) fits, so only `(x: i32, y: i32)` breaks.
    assert_eq!(
        CodeRenderer::new(&rust, &imports, 35)
            .render(&cascaded)
            .unwrap(),
        "fn f<FirstBound, SecondBound>(\n    x: i32,\n    y: i32,\n)"
    );
    // Width 25: first group breaks, which cascades into `(x: i32, y: i32)` even though
    // `>(x: i32, y: i32)` (17 cols) would otherwise fit on the closing line.
    assert_eq!(
        CodeRenderer::new(&rust, &imports, 25)
            .render(&cascaded)
            .unwrap(),
        "fn f<\n    FirstBound,\n    SecondBound,\n>(\n    x: i32,\n    y: i32,\n)"
    );

    // Optimization equivalence across all 4 (pruning x inlining) combinations.
    for width in [25, 35, 80] {
        assert_optimization_equivalent(&rust, &cascaded, width);
    }

    // DirectAdapter walks CascadeBreakToTail flat without error.
    let renderer = CodeRenderer::new(&rust, &imports, 80);
    let mut direct = DirectAdapter::new("    ", 80);
    direct.begin_group(LayoutGroup::IndependentBreaks).unwrap();
    renderer.walk_nodes(&cascaded.nodes, &mut direct).unwrap();
    direct.end_group().unwrap();
    assert_eq!(
        direct.finish().unwrap(),
        "fn f<FirstBound, SecondBound>(x: i32, y: i32)"
    );

    // Non-group first child in CascadeBreakToTail never leaks cascade state to later groups.
    let non_group_first = CodeBlock {
        nodes: vec![CodeNode::Layout(
            LayoutBlock::consistent(
                LayoutBreakMode::Space,
                "",
                "",
                "",
                "",
                vec![
                    CodeNode::Literal("prefix".to_owned()),
                    CodeNode::Nested(delimited_coupled(
                        LayoutDelimiters::symmetric("(", ")"),
                        LayoutBreakMode::Space,
                        TrailingCommaPolicy::IfBroken,
                        ",",
                        vec![CodeNode::Literal("a".to_owned())],
                    )),
                ],
            )
            .with_group_binding(GroupBinding::CascadeBreakToTail),
        )],
    };
    assert_eq!(renderer.render(&non_group_first).unwrap(), "prefix(a)");
}

#[test]
fn cascade_break_to_tail_validates_container_and_scopes_source_and_choice_targets() {
    use crate::code_node::{
        CandidateEdgeWrap, ChoiceRecipe, FallbackTemplate, GroupBinding, LayoutBlock,
        LeadingCandidateFit, LeadingCandidateTemplate,
    };
    use crate::lang::layout::{LayoutDelimiters, delimited_coupled};
    use crate::lang::rust::Rust;

    let rust = Rust::new();
    let imports = ImportGroup::new();

    // Non-plain CascadeBreakToTail (non-empty prefix, coupled edges, or forced break)
    // is rejected during layout structure validation.
    let invalid_prefixed = CodeBlock {
        nodes: vec![CodeNode::Layout(
            LayoutBlock::consistent(
                LayoutBreakMode::Space,
                "(",
                ")",
                "(",
                ")",
                vec![CodeNode::Literal("x".to_owned())],
            )
            .with_group_binding(GroupBinding::CascadeBreakToTail),
        )],
    };
    assert!(
        CodeRenderer::new(&rust, &imports, 80)
            .render(&invalid_prefixed)
            .is_err()
    );

    let invalid_forced = CodeBlock {
        nodes: vec![CodeNode::Layout(
            LayoutBlock::consistent(
                LayoutBreakMode::Space,
                "",
                "",
                "",
                "",
                vec![CodeNode::Literal("x".to_owned())],
            )
            .with_force_break(true)
            .with_group_binding(GroupBinding::CascadeBreakToTail),
        )],
    };
    assert!(
        CodeRenderer::new(&rust, &imports, 80)
            .render(&invalid_forced)
            .is_err()
    );

    // A preceding broken Op::Group before an empty/inlined `first` inside
    // CascadeBreakToTail must never arm the cascade onto `second`.
    let preceding_long = delimited_coupled(
        LayoutDelimiters::symmetric("[", "]"),
        LayoutBreakMode::Space,
        TrailingCommaPolicy::Never,
        "",
        vec![
            CodeNode::Literal("aaa".to_owned()),
            CodeNode::SoftBreak,
            CodeNode::Literal("bbb".to_owned()),
        ],
    );
    let empty_first = LayoutBlock::consistent(LayoutBreakMode::Space, "", "", "", "", Vec::new());
    let short_second = delimited_coupled(
        LayoutDelimiters::symmetric("(", ")"),
        LayoutBreakMode::Space,
        TrailingCommaPolicy::IfBroken,
        ",",
        vec![
            CodeNode::Literal("x".to_owned()),
            CodeNode::Literal(",".to_owned()),
            CodeNode::SoftBreak,
            CodeNode::Literal("y".to_owned()),
        ],
    );
    let mut cascade_nodes = vec![CodeNode::Layout(empty_first)];
    cascade_nodes.extend(short_second.nodes);
    let mut scoped_nodes = preceding_long.nodes;
    scoped_nodes.push(CodeNode::Newline);
    scoped_nodes.push(CodeNode::Layout(
        LayoutBlock::consistent(LayoutBreakMode::Space, "", "", "", "", cascade_nodes)
            .with_group_binding(GroupBinding::CascadeBreakToTail),
    ));
    let scoped_long_block = CodeBlock {
        nodes: scoped_nodes,
    };
    // Width 6 forces `[aaa bbb]` to break (9 > 6) while `(x, y)` (6 <= 6)
    // must remain flat across both inlining modes.
    assert_eq!(
        CodeRenderer::new(&rust, &imports, 6)
            .render(&scoped_long_block)
            .unwrap(),
        "[\n    aaa\n    bbb\n]\n(x, y)"
    );
    assert_optimization_equivalent(&rust, &scoped_long_block, 6);

    // When `second` is a Choice containing a descendant Layout(Group) and
    // `cascade_broken_suffix = Some("\n{")`, a broken `first` switches candidate 0's
    // suffix without leaking `BreakParent` into the descendant `<T, U>` group.
    let first_generics = delimited_coupled(
        LayoutDelimiters::symmetric("impl<", ">"),
        LayoutBreakMode::Space,
        TrailingCommaPolicy::IfBroken,
        ",",
        vec![
            CodeNode::Literal("FirstVeryLongParam".to_owned()),
            CodeNode::Literal(",".to_owned()),
            CodeNode::SoftBreak,
            CodeNode::Literal("SecondParam".to_owned()),
        ],
    );
    let inner_target_args = delimited_coupled(
        LayoutDelimiters::symmetric("<", ">"),
        LayoutBreakMode::Space,
        TrailingCommaPolicy::IfBroken,
        ",",
        vec![
            CodeNode::Literal("T".to_owned()),
            CodeNode::Literal(",".to_owned()),
            CodeNode::SoftBreak,
            CodeNode::Literal("U".to_owned()),
        ],
    );
    let mut target_body = vec![CodeNode::Literal("Pair".to_owned())];
    target_body.extend(inner_target_args.nodes);
    let choice_recipe = ChoiceRecipe::new(
        LayoutBreakMode::Space,
        false,
        vec![
            LeadingCandidateTemplate {
                fit: LeadingCandidateFit::AllLinesFlat,
                prefix: " ".to_owned(),
                suffix: " {".to_owned(),
                edge_wrap: CandidateEdgeWrap::None,
                trailing_separator: None,
            },
            LeadingCandidateTemplate {
                fit: LeadingCandidateFit::AllLinesFlat,
                prefix: String::new(),
                suffix: "\n{".to_owned(),
                edge_wrap: CandidateEdgeWrap::HardLineIndented {
                    extra_indent: 1,
                    break_before_suffix: false,
                },
                trailing_separator: None,
            },
        ],
        FallbackTemplate {
            prefix: String::new(),
            suffix: "\n{".to_owned(),
            edge_wrap: CandidateEdgeWrap::HardLineIndented {
                extra_indent: 1,
                break_before_suffix: false,
            },
            trailing_separator: None,
        },
    )
    .with_cascade_broken_suffix("\n{");
    let mut impl_nodes = first_generics.nodes;
    impl_nodes.push(CodeNode::Layout(LayoutBlock::choice(
        choice_recipe,
        target_body,
    )));
    let impl_block = CodeBlock {
        nodes: vec![CodeNode::Layout(
            LayoutBlock::consistent(LayoutBreakMode::Space, "", "", "", "", impl_nodes)
                .with_group_binding(GroupBinding::CascadeBreakToTail),
        )],
    };

    // Width 60: single line with `" {"`.
    assert_eq!(
        CodeRenderer::new(&rust, &imports, 60)
            .render(&impl_block)
            .unwrap(),
        "impl<FirstVeryLongParam, SecondParam> Pair<T, U> {"
    );
    // Width 40: `first` fits (37 <= 40), candidate 0 overflows (50 > 40), candidate 1 puts `Pair<T, U>` on next line.
    assert_eq!(
        CodeRenderer::new(&rust, &imports, 40)
            .render(&impl_block)
            .unwrap(),
        "impl<FirstVeryLongParam, SecondParam>\n    Pair<T, U>\n{"
    );
    // Width 25: `first` breaks, candidate 0 switches suffix to `"\n{"` while keeping descendant `<T, U>` flat.
    assert_eq!(
        CodeRenderer::new(&rust, &imports, 25)
            .render(&impl_block)
            .unwrap(),
        "impl<\n    FirstVeryLongParam,\n    SecondParam,\n> Pair<T, U>\n{"
    );
    for width in [25, 40, 60] {
        assert_optimization_equivalent(&rust, &impl_block, width);
    }
}

#[test]
fn tabular_alignment_covers_columns_subruns_unicode_flushes_rows_and_direct_parity() {
    use crate::code_node::{
        CandidateEdgeWrap, ChoiceRecipe, FallbackTemplate, LayoutBlock, LeadingCandidateFit,
        LeadingCandidateTemplate, SuffixBreakPolicy, SuffixWidthMode, TabColumnKind, TabRowMode,
    };
    use crate::lang::go::Go;
    use crate::lang::layout::{
        ChoiceSuffixBreak, LayoutDelimiters, aligned_line_suffix, delimited_coupled,
        prefer_inner_choice_first_line, tab_column, tab_row,
    };

    let go = Go::new();
    let imports = ImportGroup::new();
    let renderer = CodeRenderer::new(&go, &imports, 80);

    // 1. Multi-column sub-runs + Unicode scalar width + blank-line reset + OptionalSpacer.
    let make_row = |name: &str, ty: &str, tag: Option<&str>| -> CodeNode {
        let mut nodes = vec![CodeNode::Literal(name.to_owned())];
        nodes.extend(tab_column(TabColumnKind::Space).nodes);
        nodes.push(CodeNode::Literal(ty.to_owned()));
        if let Some(tag) = tag {
            nodes.extend(tab_column(TabColumnKind::Space).nodes);
            nodes.push(CodeNode::Literal(tag.to_owned()));
        }
        CodeNode::Nested(tab_row(TabRowMode::FlushAfterMultiline, nodes))
    };

    let table_block = CodeBlock {
        nodes: vec![
            CodeNode::Indent,
            make_row("αβ", "int", Some("`json:\"a\"`")),
            CodeNode::Newline,
            make_row("abcd", "string", None),
            CodeNode::Newline,
            make_row("中文", "bool", Some("`json:\"z\"`")),
            CodeNode::Newline,
            make_row("Longer", "int64", Some("`json:\"l\"`")),
            CodeNode::Newline,
            CodeNode::Newline,
            make_row("X", "int", None),
            CodeNode::Newline,
            make_row("Y", "int", None),
            CodeNode::Newline,
            CodeNode::Dedent,
        ],
    };

    let expected_table = concat!(
        "\tαβ     int `json:\"a\"`\n",
        "\tabcd   string\n",
        "\t中文     bool  `json:\"z\"`\n",
        "\tLonger int64 `json:\"l\"`\n",
        "\n",
        "\tX int\n",
        "\tY int\n",
    );
    assert_eq!(renderer.render(&table_block).unwrap(), expected_table);
    assert_optimization_equivalent(&go, &table_block, 80);

    // DirectAdapter parity on the exact same tree.
    let mut direct = DirectAdapter::new("\t", 80);
    direct.begin_group(LayoutGroup::IndependentBreaks).unwrap();
    renderer
        .walk_nodes(&table_block.nodes, &mut direct)
        .unwrap();
    direct.end_group().unwrap();
    assert_eq!(direct.finish().unwrap(), expected_table);

    // 1b. TabColumnKind::OptionalSpacer: 0 spaces when every cell in sub-run is
    // empty, `max_chars - cell_chars + 1` spaces when any row in sub-run has a
    // non-empty column (matching Go `text/tabwriter`).
    let make_untyped_assign = |name: &str, rhs: &str| -> CodeNode {
        let mut nodes = vec![CodeNode::Literal(name.to_owned())];
        nodes.extend(tab_column(TabColumnKind::Space).nodes);
        nodes.extend(tab_column(TabColumnKind::OptionalSpacer).nodes);
        nodes.push(CodeNode::Literal(format!("= {rhs}")));
        CodeNode::Nested(tab_row(TabRowMode::FlushAfterMultiline, nodes))
    };
    let make_typed_assign = |name: &str, ty: &str, rhs: &str| -> CodeNode {
        let mut nodes = vec![CodeNode::Literal(name.to_owned())];
        nodes.extend(tab_column(TabColumnKind::Space).nodes);
        nodes.push(CodeNode::Literal(ty.to_owned()));
        nodes.extend(tab_column(TabColumnKind::Space).nodes);
        nodes.push(CodeNode::Literal(format!("= {rhs}")));
        CodeNode::Nested(tab_row(TabRowMode::FlushAfterMultiline, nodes))
    };
    let opt_spacer_block = CodeBlock {
        nodes: vec![
            make_untyped_assign("a", "1"),
            CodeNode::Newline,
            make_untyped_assign("longName", "2"),
            CodeNode::Newline,
            CodeNode::Literal("// separator".to_owned()),
            CodeNode::Newline,
            make_untyped_assign("a", "1"),
            CodeNode::Newline,
            make_typed_assign("b", "int", "2"),
            CodeNode::Newline,
        ],
    };
    let expected_opt = concat!(
        "a        = 1\n",
        "longName = 2\n",
        "// separator\n",
        "a     = 1\n",
        "b int = 2\n",
    );
    assert_eq!(renderer.render(&opt_spacer_block).unwrap(), expected_opt);
    assert_optimization_equivalent(&go, &opt_spacer_block, 80);
    let mut direct_opt = DirectAdapter::new("\t", 80);
    direct_opt
        .begin_group(LayoutGroup::IndependentBreaks)
        .unwrap();
    renderer
        .walk_nodes(&opt_spacer_block.nodes, &mut direct_opt)
        .unwrap();
    direct_opt.end_group().unwrap();
    assert_eq!(direct_opt.finish().unwrap(), expected_opt);

    // 2. TabColumnKind::SpaceWhenExpanded + TabRowMode::SingleLineOnly + nested TabRow + adaptive rollback.
    let make_kv = |key: &str, val: CodeBlock| -> CodeBlock {
        let mut nodes = vec![CodeNode::Literal(format!("{key}:"))];
        nodes.extend(tab_column(TabColumnKind::SpaceWhenExpanded).nodes);
        nodes.extend(val.nodes);
        tab_row(TabRowMode::SingleLineOnly, nodes)
    };
    let inner_nested = delimited_coupled(
        LayoutDelimiters::symmetric("Nested{", "}"),
        LayoutBreakMode::Space,
        TrailingCommaPolicy::IfBroken,
        ",",
        crate::lang::layout::comma_separated(vec![
            make_kv("X", CodeBlock::of("1", ()).unwrap()),
            make_kv("LongInner", CodeBlock::of("2", ()).unwrap()),
        ]),
    );
    let outer_cfg = delimited_coupled(
        LayoutDelimiters::symmetric("Config{", "}"),
        LayoutBreakMode::Space,
        TrailingCommaPolicy::IfBroken,
        ",",
        crate::lang::layout::comma_separated(vec![
            make_kv("Host", CodeBlock::of("\"a\"", ()).unwrap()),
            make_kv("LongKey", inner_nested),
            make_kv("Port", CodeBlock::of("80", ()).unwrap()),
        ]),
    );
    let hugged = prefer_inner_choice_first_line(
        LayoutDelimiters::symmetric("call(", ")"),
        ChoiceSuffixBreak::NewLine,
        Some(","),
        LayoutBreakMode::Space,
        outer_cfg.nodes,
    );

    let wide = CodeRenderer::new(&go, &imports, 120)
        .render(&hugged)
        .unwrap();
    assert_eq!(
        wide,
        "call(Config{Host: \"a\", LongKey: Nested{X: 1, LongInner: 2}, Port: 80})"
    );
    let medium = CodeRenderer::new(&go, &imports, 45)
        .render(&hugged)
        .unwrap();
    assert_eq!(
        medium,
        concat!(
            "call(Config{\n",
            "\tHost:    \"a\",\n",
            "\tLongKey: Nested{X: 1, LongInner: 2},\n",
            "\tPort:    80,\n",
            "})",
        )
    );
    let narrow = CodeRenderer::new(&go, &imports, 10)
        .render(&hugged)
        .unwrap();
    assert_eq!(
        narrow,
        concat!(
            "call(\n",
            "\tConfig{\n",
            "\t\tHost: \"a\",\n",
            "\t\tLongKey: Nested{\n",
            "\t\t\tX:         1,\n",
            "\t\t\tLongInner: 2,\n",
            "\t\t},\n",
            "\t\tPort: 80,\n",
            "\t},\n",
            ")",
        )
    );
    for width in [10, 45, 120] {
        assert_optimization_equivalent(&go, &hugged, width);
    }

    // 2b. Multiline TabRow ending immediately after `\n` isolates from the next
    // row via `BeforeLine` without blocking the two following rows from aligning.
    let multiline_trailing_nl = CodeBlock {
        nodes: vec![
            CodeNode::Nested(tab_row(
                TabRowMode::FlushAfterMultiline,
                vec![
                    CodeNode::Literal("LongHeader".to_owned()),
                    CodeNode::Nested(tab_column(TabColumnKind::Space)),
                    CodeNode::Literal("Pair[".to_owned()),
                    CodeNode::Newline,
                    CodeNode::Literal("]".to_owned()),
                    CodeNode::Newline,
                ],
            )),
            make_row("A", "int", None),
            CodeNode::Newline,
            make_row("Longer", "string", None),
            CodeNode::Newline,
        ],
    };
    let expected_after_nl = "LongHeader Pair[\n]\nA      int\nLonger string\n";
    assert_eq!(
        renderer.render(&multiline_trailing_nl).unwrap(),
        expected_after_nl
    );
    let mut direct_nl = DirectAdapter::new("\t", 80);
    direct_nl
        .begin_group(LayoutGroup::IndependentBreaks)
        .unwrap();
    renderer
        .walk_nodes(&multiline_trailing_nl.nodes, &mut direct_nl)
        .unwrap();
    direct_nl.end_group().unwrap();
    assert_eq!(direct_nl.finish().unwrap(), expected_after_nl);

    // 2c. TabColumnKind::SpaceWhenExpanded directly inside Choice follows that
    // choice candidate's mode without leaking to an unrelated enclosing LayoutGroup.
    let choice_body = vec![
        CodeNode::Literal("a:".to_owned()),
        CodeNode::Nested(tab_column(TabColumnKind::SpaceWhenExpanded)),
        CodeNode::Literal("1,".to_owned()),
        CodeNode::SoftBreak,
        CodeNode::Literal("longer:".to_owned()),
        CodeNode::Nested(tab_column(TabColumnKind::SpaceWhenExpanded)),
        CodeNode::Literal("2".to_owned()),
    ];
    let choice_block = LayoutBlock::choice(
        ChoiceRecipe::new(
            LayoutBreakMode::Space,
            false,
            vec![LeadingCandidateTemplate {
                fit: LeadingCandidateFit::Flat,
                prefix: "{".to_owned(),
                suffix: "}".to_owned(),
                edge_wrap: CandidateEdgeWrap::None,
                trailing_separator: None,
            }],
            FallbackTemplate {
                prefix: "{".to_owned(),
                suffix: "}".to_owned(),
                edge_wrap: CandidateEdgeWrap::HardLineIndented {
                    extra_indent: 1,
                    break_before_suffix: true,
                },
                trailing_separator: None,
            },
        ),
        choice_body,
    );
    // Wrap the choice in a forced-broken outer LayoutGroup so any accidental
    // skipping past `Choice` would falsely align the flat candidate!
    let outer_forced = LayoutBlock::consistent(
        LayoutBreakMode::Space,
        "(",
        ")",
        "(",
        ")",
        vec![CodeNode::Layout(choice_block)],
    )
    .with_coupled_edges()
    .with_force_break(true);
    let choice_wrapped = CodeBlock {
        nodes: vec![CodeNode::Layout(outer_forced)],
    };
    assert_eq!(
        CodeRenderer::new(&go, &imports, 80)
            .render(&choice_wrapped)
            .unwrap(),
        "(\n\t{a: 1, longer: 2}\n)"
    );
    assert_eq!(
        CodeRenderer::new(&go, &imports, 12)
            .render(&choice_wrapped)
            .unwrap(),
        "(\n\t{\n\t\ta:      1,\n\t\tlonger: 2\n\t}\n)"
    );
    for width in [12, 80] {
        assert_optimization_equivalent(&go, &choice_wrapped, width);
    }

    // 3. Aligned LineSuffix parity across DirectAdapter and LayoutAdapter,
    // including empty-text `StatementBegin`-only suffix (must emit no stray space).
    let aligned_comments = CodeBlock {
        nodes: vec![
            CodeNode::Literal("x := 1".to_owned()),
            CodeNode::Nested(aligned_line_suffix(
                SuffixWidthMode::IgnoreWidth,
                SuffixBreakPolicy::KeepParent,
                vec![CodeNode::Comment("short".to_owned())],
            )),
            CodeNode::Newline,
            CodeNode::Literal("veryLong := 2".to_owned()),
            CodeNode::Nested(aligned_line_suffix(
                SuffixWidthMode::IgnoreWidth,
                SuffixBreakPolicy::KeepParent,
                vec![CodeNode::Comment("long".to_owned())],
            )),
            CodeNode::Newline,
            CodeNode::Literal("bare := 3".to_owned()),
            CodeNode::Nested(aligned_line_suffix(
                SuffixWidthMode::IgnoreWidth,
                SuffixBreakPolicy::KeepParent,
                vec![CodeNode::StatementBegin],
            )),
            CodeNode::Newline,
        ],
    };
    let expected_comments = "x := 1        // short\nveryLong := 2 // long\nbare := 3\n";
    assert_eq!(
        renderer.render(&aligned_comments).unwrap(),
        expected_comments
    );
    assert_optimization_equivalent(&go, &aligned_comments, 80);

    let mut direct_comments = DirectAdapter::new("\t", 80);
    direct_comments
        .begin_group(LayoutGroup::IndependentBreaks)
        .unwrap();
    renderer
        .walk_nodes(&aligned_comments.nodes, &mut direct_comments)
        .unwrap();
    direct_comments.end_group().unwrap();
    assert_eq!(direct_comments.finish().unwrap(), expected_comments);

    // 4. Fail-closed invariants on LayoutProgram IR, DirectAdapter, LayoutAdapter,
    // and end-to-end CodeRenderer::render() after `nodes_mut()` mutation.
    use super::layout::engine::render as render_ir;
    use super::layout::ir::{LayoutProgram, Op};

    let mut unclosed_row = LayoutProgram::new();
    unclosed_row.root = unclosed_row.push_ops([Op::TabRowBegin {
        mode: TabRowMode::SingleLineOnly,
    }]);
    assert_eq!(
        render_ir(&unclosed_row, "\t", 1, 80),
        Err(RenderError::UnclosedGroup {
            path: RenderPath::Layout,
        }
        .into())
    );

    let mut unmatched_row = LayoutProgram::new();
    unmatched_row.root = unmatched_row.push_ops([Op::TabRowEnd]);
    assert_eq!(
        render_ir(&unmatched_row, "\t", 1, 80),
        Err(RenderError::UnmatchedLayoutEnd {
            path: RenderPath::Layout,
        }
        .into())
    );

    let mut bad_suffix = LayoutProgram::new();
    let suffix_body = bad_suffix.push_ops([Op::TabRowBegin {
        mode: TabRowMode::SingleLineOnly,
    }]);
    bad_suffix.root = bad_suffix.push_ops([Op::LineSuffix {
        range: suffix_body,
        width_mode: ResolvedSuffixWidth::IgnoreWidth,
    }]);
    assert!(matches!(
        render_ir(&bad_suffix, "\t", 1, 80),
        Err(SigilStitchError::Render {
            source: RenderError::InternalLayoutInvariant {
                violation: LayoutInvariantViolation::DisallowedLineSuffixOp { .. },
            }
        })
    ));

    let mut direct_err = DirectAdapter::new("\t", 80);
    assert_eq!(
        direct_err.end_tab_row(),
        Err(RenderError::UnmatchedLayoutEnd {
            path: RenderPath::Direct,
        }
        .into())
    );
    direct_err
        .begin_tab_row(TabRowMode::SingleLineOnly)
        .unwrap();
    assert_eq!(
        direct_err.finish(),
        Err(RenderError::UnclosedGroup {
            path: RenderPath::Direct,
        }
        .into())
    );

    // End-to-end CodeRenderer::render() rejects mutated malformed TabColumn and TabRow.
    let mut mutated_col = CodeBlock::__sigil_tab_column(TabColumnKind::Space);
    if let CodeNode::Layout(layout) = &mut mutated_col.nodes_mut()[0] {
        layout.nodes_mut().push(CodeNode::Literal("x".to_owned()));
        assert!(!layout.has_valid_edge_structure());
    }
    assert!(renderer.render(&mutated_col).is_err());

    let mut mutated_row =
        CodeBlock::__sigil_tab_row(TabRowMode::SingleLineOnly, CodeBlock::of("x", ()).unwrap());
    if let CodeNode::Layout(layout) = &mut mutated_row.nodes_mut()[0] {
        layout.nodes_mut().push(CodeNode::Indent);
        assert!(!layout.has_valid_edge_structure());
        assert!(layout.requires_balanced_body_indent());
    }
    assert!(renderer.render(&mutated_row).is_err());

    // DirectAdapter and LayoutAdapter both eagerly reject tab ops inside LineSuffix.
    let mut direct_suffix = DirectAdapter::new("\t", 80);
    direct_suffix
        .begin_line_suffix(
            ResolvedSuffixWidth::IgnoreWidth,
            SuffixBreakPolicy::KeepParent,
            false,
        )
        .unwrap();
    for res in [
        direct_suffix.column_break(TabColumnKind::Space),
        direct_suffix.begin_tab_row(TabRowMode::SingleLineOnly),
        direct_suffix.end_tab_row(),
    ] {
        assert!(matches!(
            res,
            Err(SigilStitchError::Render {
                source: RenderError::InternalLayoutInvariant {
                    violation: LayoutInvariantViolation::DisallowedLineSuffixOp { .. },
                }
            })
        ));
    }

    let mut layout_suffix = LayoutAdapter::new("\t", 80);
    layout_suffix
        .begin_line_suffix(
            ResolvedSuffixWidth::IgnoreWidth,
            SuffixBreakPolicy::KeepParent,
            false,
        )
        .unwrap();
    for res in [
        layout_suffix.column_break(TabColumnKind::Space),
        layout_suffix.begin_tab_row(TabRowMode::SingleLineOnly),
        layout_suffix.end_tab_row(),
    ] {
        assert!(matches!(
            res,
            Err(SigilStitchError::Render {
                source: RenderError::InternalLayoutInvariant {
                    violation: LayoutInvariantViolation::DisallowedLineSuffixOp { .. },
                }
            })
        ));
    }

    // Empty indent_unit and trailing-newline-free final row.
    let no_trailing_nl = CodeBlock {
        nodes: vec![
            make_row("a", "1", None),
            CodeNode::Newline,
            make_row("long", "2", None),
        ],
    };
    let mut direct_empty_indent = DirectAdapter::new("", 80);
    direct_empty_indent
        .begin_group(LayoutGroup::IndependentBreaks)
        .unwrap();
    renderer
        .walk_nodes(&no_trailing_nl.nodes, &mut direct_empty_indent)
        .unwrap();
    direct_empty_indent.end_group().unwrap();
    assert_eq!(direct_empty_indent.finish().unwrap(), "a    1\nlong 2");

    // `SpaceWhenExpanded` outside any LayoutGroup emits a plain single space.
    let standalone_conditional = CodeBlock {
        nodes: vec![
            CodeNode::Literal("a:".to_owned()),
            CodeNode::Nested(tab_column(TabColumnKind::SpaceWhenExpanded)),
            CodeNode::Literal("1".to_owned()),
            CodeNode::Newline,
            CodeNode::Literal("longer:".to_owned()),
            CodeNode::Nested(tab_column(TabColumnKind::SpaceWhenExpanded)),
            CodeNode::Literal("2".to_owned()),
        ],
    };
    assert_eq!(
        renderer.render(&standalone_conditional).unwrap(),
        "a: 1\nlonger: 2"
    );
    let mut direct_cond = DirectAdapter::new("\t", 80);
    direct_cond
        .begin_group(LayoutGroup::IndependentBreaks)
        .unwrap();
    renderer
        .walk_nodes(&standalone_conditional.nodes, &mut direct_cond)
        .unwrap();
    direct_cond.end_group().unwrap();
    assert_eq!(direct_cond.finish().unwrap(), "a: 1\nlonger: 2");

    // `SpaceWhenExpanded` inside an AdoptedTail binds to the adopted group id.
    let adopted_head = LayoutBlock::consistent(
        LayoutBreakMode::Space,
        "(",
        ")",
        "(",
        ")",
        vec![
            CodeNode::Literal("first_arg,".to_owned()),
            CodeNode::SoftBreak,
            CodeNode::Literal("second_arg".to_owned()),
        ],
    )
    .with_coupled_edges();
    let adopted_outer = LayoutBlock::consistent(
        LayoutBreakMode::Space,
        "",
        "",
        "",
        "",
        vec![
            CodeNode::Layout(adopted_head),
            CodeNode::Newline,
            CodeNode::Literal("a:".to_owned()),
            CodeNode::Nested(tab_column(TabColumnKind::SpaceWhenExpanded)),
            CodeNode::Literal("1".to_owned()),
            CodeNode::Newline,
            CodeNode::Literal("longer:".to_owned()),
            CodeNode::Nested(tab_column(TabColumnKind::SpaceWhenExpanded)),
            CodeNode::Literal("2".to_owned()),
        ],
    )
    .with_group_binding(GroupBinding::AdoptDirectChild);
    let adopted_block = CodeBlock {
        nodes: vec![CodeNode::Layout(adopted_outer)],
    };
    assert_eq!(
        CodeRenderer::new(&go, &imports, 12)
            .render(&adopted_block)
            .unwrap(),
        "(\n\tfirst_arg,\n\tsecond_arg\n)\na:      1\nlonger: 2"
    );

    // ColumnBreak overflow inside an Adaptive candidate triggers clean rollback.
    let col_overflow = prefer_inner_choice_first_line(
        LayoutDelimiters::symmetric("f(", ")"),
        ChoiceSuffixBreak::NewLine,
        None,
        LayoutBreakMode::Space,
        vec![
            CodeNode::Literal("abcd".to_owned()),
            CodeNode::Nested(tab_column(TabColumnKind::Space)),
            CodeNode::Literal("x".to_owned()),
        ],
    );
    // `f(abcd` is width 6; the TabColumn space brings it to 7 -> rolls back at width 6!
    assert_eq!(
        CodeRenderer::new(&go, &imports, 6)
            .render(&col_overflow)
            .unwrap(),
        "f(\n\tabcd x\n)"
    );

    // Empty output with only an OptionalSpacer column break renders cleanly as "".
    let empty_optional_spacer = CodeBlock {
        nodes: vec![CodeNode::Nested(tab_column(TabColumnKind::OptionalSpacer))],
    };
    assert_eq!(renderer.render(&empty_optional_spacer).unwrap(), "");

    // Multiline FlushAfterMultiline TabRow ending at EOF without a trailing `\n`.
    let eof_multiline_row = CodeBlock {
        nodes: vec![CodeNode::Nested(tab_row(
            TabRowMode::FlushAfterMultiline,
            vec![
                CodeNode::Literal("a".to_owned()),
                CodeNode::Nested(tab_column(TabColumnKind::Space)),
                CodeNode::Literal("1\n2".to_owned()),
            ],
        ))],
    };
    assert_eq!(renderer.render(&eof_multiline_row).unwrap(), "a 1\n2");

    // LayoutBlock delimiter modifiers are benign no-ops on TabRow and TabColumn recipes.
    let noop_tab_row = LayoutBlock::tab_row(TabRowMode::SingleLineOnly, Vec::new())
        .with_trailing_comma(TrailingCommaPolicy::IfBroken)
        .with_trailing_separator(TrailingCommaPolicy::IfBroken, ",")
        .with_force_break(true);
    assert!(noop_tab_row.has_valid_edge_structure());
}

#[test]
fn choice_fallback_cascade_and_stacked_cascade_indent_tails_work_and_match_optimizations() {
    use crate::code_node::{
        CandidateEdgeWrap, FallbackTemplate, GroupBinding, LayoutForceBreak, LeadingCandidateFit,
        LeadingCandidateTemplate,
    };
    use crate::lang::java::Java;
    use crate::lang::layout::ordered_choice;

    let java = Java::new();
    let imports = ImportGroup::new();

    // 1. Choice fallback cascade: Tier 1 (Flat) and Tier 2 (AllLinesFlat) keep
    // the cascaded sibling inline when it fits; Tier 3 (Fallback) forces the
    // sibling onto its broken candidate.
    let three_tier = |flat_open: &str, broken_open: &str, close: &str, body: Vec<CodeNode>| {
        let broken_wrap = CandidateEdgeWrap::HardLineIndented {
            extra_indent: 2,
            break_before_suffix: false,
        };
        ordered_choice(
            LayoutBreakMode::Space,
            LayoutForceBreak::Automatic,
            vec![
                LeadingCandidateTemplate {
                    fit: LeadingCandidateFit::Flat,
                    prefix: flat_open.to_owned(),
                    suffix: close.to_owned(),
                    edge_wrap: CandidateEdgeWrap::None,
                    trailing_separator: None,
                },
                LeadingCandidateTemplate {
                    fit: LeadingCandidateFit::AllLinesFlat,
                    prefix: broken_open.to_owned(),
                    suffix: close.to_owned(),
                    edge_wrap: broken_wrap,
                    trailing_separator: None,
                },
            ],
            FallbackTemplate {
                prefix: broken_open.to_owned(),
                suffix: close.to_owned(),
                edge_wrap: broken_wrap,
                trailing_separator: None,
            },
            body,
        )
    };

    let head_choice = three_tier(
        "(",
        "(",
        ")",
        vec![
            CodeNode::Literal("firstArg,".to_owned()),
            CodeNode::SoftBreak,
            CodeNode::Literal("secondArg".to_owned()),
        ],
    );
    let tail_choice = three_tier(" ", "", "", vec![CodeNode::Literal("throws E".to_owned())]);
    let mut cascaded_nodes = head_choice.nodes;
    cascaded_nodes.extend(tail_choice.nodes);
    let choice_cascade = CodeBlock {
        nodes: vec![
            CodeNode::Literal("void veryLongMethodName".to_owned()),
            CodeNode::Layout(
                LayoutBlock::consistent(LayoutBreakMode::Space, "", "", "", "", cascaded_nodes)
                    .with_group_binding(GroupBinding::CascadeBreakToTail),
            ),
        ],
    };

    // Tier 1 (width 60): both flat.
    assert_eq!(
        CodeRenderer::new(&java, &imports, 60)
            .render(&choice_cascade)
            .unwrap(),
        "void veryLongMethodName(firstArg, secondArg) throws E"
    );
    // Tier 2 (width 37): head uses AllLinesFlat (`        firstArg, secondArg)`),
    // tail stays inline (` throws E` fits at 37 cols).
    assert_eq!(
        CodeRenderer::new(&java, &imports, 37)
            .render(&choice_cascade)
            .unwrap(),
        "void veryLongMethodName(\n        firstArg, secondArg) throws E"
    );
    // Tier 3 (width 24): head hits Fallback, which forces `throws E` onto its own +2x line.
    assert_eq!(
        CodeRenderer::new(&java, &imports, 24)
            .render(&choice_cascade)
            .unwrap(),
        "void veryLongMethodName(\n        firstArg,\n        secondArg)\n        throws E"
    );
    for width in [24, 37, 60] {
        assert_optimization_equivalent(&java, &choice_cascade, width);
    }

    // Chained Choice cascades (`first -> second -> third`) with and without trailing `rest`.
    let make_chain = |with_rest: bool| {
        let first = LayoutBlock::consistent(
            LayoutBreakMode::Space,
            "",
            "",
            "",
            "",
            vec![
                CodeNode::Literal("FirstPart,".to_owned()),
                CodeNode::SoftBreak,
                CodeNode::Literal("SecondPart".to_owned()),
            ],
        );
        let second = three_tier(
            " ",
            "",
            "",
            vec![
                CodeNode::Literal("ext BaseOne,".to_owned()),
                CodeNode::SoftBreak,
                CodeNode::Literal("BaseTwo".to_owned()),
            ],
        );
        let third = three_tier(" ", "", "", vec![CodeNode::Literal("imp Iface".to_owned())]);
        let mut inner_nodes = vec![CodeNode::Layout(first)];
        inner_nodes.extend(second.nodes);
        if with_rest {
            inner_nodes.push(CodeNode::Literal(" /*rest*/".to_owned()));
        }
        let inner_cascade =
            LayoutBlock::consistent(LayoutBreakMode::Space, "", "", "", "", inner_nodes)
                .with_group_binding(GroupBinding::CascadeBreakToTail);
        let mut outer_nodes = vec![CodeNode::Layout(inner_cascade)];
        outer_nodes.extend(third.nodes);
        CodeBlock {
            nodes: vec![CodeNode::Layout(
                LayoutBlock::consistent(LayoutBreakMode::Space, "", "", "", "", outer_nodes)
                    .with_group_binding(GroupBinding::CascadeBreakToTail),
            )],
        }
    };
    let chained = make_chain(false);
    assert_eq!(
        CodeRenderer::new(&java, &imports, 16)
            .render(&chained)
            .unwrap(),
        "FirstPart,\nSecondPart\n        ext BaseOne,\n        BaseTwo\n        imp Iface"
    );
    assert_optimization_equivalent(&java, &chained, 16);
    assert_optimization_equivalent(&java, &chained, 80);
    let chained_with_rest = make_chain(true);
    assert_optimization_equivalent(&java, &chained_with_rest, 16);
    assert_optimization_equivalent(&java, &chained_with_rest, 80);

    // 2. Stacked 2-level `CascadeIndentToTail` (outer + trailing inner group spine)
    // plus non-trailing earlier `CodeNode::Sequence` group that must NOT double-indent.
    let inner_type_name = LayoutBlock::consistent(
        LayoutBreakMode::Space,
        "",
        "",
        "",
        "",
        vec![
            CodeNode::Indent,
            CodeNode::Indent,
            CodeNode::Sequence(vec![
                CodeNode::Literal("Map<".to_owned()),
                CodeNode::SoftBreak,
                CodeNode::Literal("Key>".to_owned()),
            ]),
            CodeNode::SoftBreak,
            CodeNode::Literal("fnName".to_owned()),
            CodeNode::Dedent,
            CodeNode::Dedent,
        ],
    );
    let outer_head = LayoutBlock::consistent(
        LayoutBreakMode::Space,
        "",
        "",
        "",
        "",
        vec![
            CodeNode::Literal("<T>".to_owned()),
            CodeNode::Indent,
            CodeNode::Indent,
            CodeNode::SoftBreak,
            CodeNode::Layout(inner_type_name.clone()),
            CodeNode::Dedent,
            CodeNode::Dedent,
        ],
    );
    let params = three_tier(
        "(",
        "(",
        ")",
        vec![
            CodeNode::Literal("a,".to_owned()),
            CodeNode::SoftBreak,
            CodeNode::Literal("b".to_owned()),
        ],
    );

    // 1-level CascadeIndentToTail: non-trailing Sequence must NOT contribute extra indent.
    let mut single_level_nodes = vec![CodeNode::Layout(inner_type_name)];
    single_level_nodes.extend(params.nodes.clone());
    let single_level = CodeBlock {
        nodes: vec![CodeNode::Layout(
            LayoutBlock::consistent(LayoutBreakMode::Space, "", "", "", "", single_level_nodes)
                .with_group_binding(GroupBinding::CascadeIndentToTail { extra_indent: 2 }),
        )],
    };
    assert_eq!(
        CodeRenderer::new(&java, &imports, 8)
            .render(&single_level)
            .unwrap(),
        "Map<\n        Key>\n        fnName(\n                a,\n                b)"
    );
    assert_optimization_equivalent(&java, &single_level, 8);
    assert_optimization_equivalent(&java, &single_level, 80);

    // 2-level CascadeIndentToTail: outer breaks (+2x), inner breaks (+2x) -> params at +6x.
    let mut two_level_nodes = vec![CodeNode::Layout(outer_head)];
    two_level_nodes.extend(params.nodes.clone());
    let two_level = CodeBlock {
        nodes: vec![CodeNode::Layout(
            LayoutBlock::consistent(LayoutBreakMode::Space, "", "", "", "", two_level_nodes)
                .with_group_binding(GroupBinding::CascadeIndentToTail { extra_indent: 2 }),
        )],
    };
    assert_eq!(
        CodeRenderer::new(&java, &imports, 8)
            .render(&two_level)
            .unwrap(),
        "<T>\n        Map<\n                Key>\n                fnName(\n                        a,\n                        b)"
    );
    assert_eq!(
        CodeRenderer::new(&java, &imports, 80)
            .render(&two_level)
            .unwrap(),
        "<T> Map< Key> fnName(a, b)"
    );
    for width in [8, 18, 80] {
        assert_optimization_equivalent(&java, &two_level, width);
    }

    // 3. Degenerate / no-op / error paths for `CascadeIndentToTail` and `DirectAdapter`.
    let zero_indent = CodeBlock {
        nodes: vec![CodeNode::Layout(
            LayoutBlock::consistent(
                LayoutBreakMode::Space,
                "",
                "",
                "",
                "",
                vec![
                    CodeNode::Layout(LayoutBlock::consistent(
                        LayoutBreakMode::Space,
                        "",
                        "",
                        "",
                        "",
                        vec![
                            CodeNode::Literal("x".to_owned()),
                            CodeNode::SoftBreak,
                            CodeNode::Literal("y".to_owned()),
                        ],
                    )),
                    CodeNode::Literal(" z".to_owned()),
                ],
            )
            .with_group_binding(GroupBinding::CascadeIndentToTail { extra_indent: 0 }),
        )],
    };
    assert_eq!(
        CodeRenderer::new(&java, &imports, 2)
            .render(&zero_indent)
            .unwrap(),
        "x\ny z"
    );

    // Non-layout head or Choice head without trailing Op::Group degrades gracefully to no extra indent.
    let non_layout_head = CodeBlock {
        nodes: vec![CodeNode::Layout(
            LayoutBlock::consistent(
                LayoutBreakMode::Space,
                "",
                "",
                "",
                "",
                vec![
                    CodeNode::Literal("plain".to_owned()),
                    CodeNode::Literal(" tail".to_owned()),
                ],
            )
            .with_group_binding(GroupBinding::CascadeIndentToTail { extra_indent: 2 }),
        )],
    };
    assert_eq!(
        CodeRenderer::new(&java, &imports, 80)
            .render(&non_layout_head)
            .unwrap(),
        "plain tail"
    );

    let choice_head_cascade_indent = CodeBlock {
        nodes: vec![CodeNode::Layout(
            LayoutBlock::consistent(
                LayoutBreakMode::Space,
                "",
                "",
                "",
                "",
                vec![
                    three_tier("(", "(", ")", vec![CodeNode::Literal("x".to_owned())])
                        .nodes
                        .into_iter()
                        .next()
                        .unwrap(),
                    CodeNode::Literal(" tail".to_owned()),
                ],
            )
            .with_group_binding(GroupBinding::CascadeIndentToTail { extra_indent: 2 }),
        )],
    };
    assert_eq!(
        CodeRenderer::new(&java, &imports, 80)
            .render(&choice_head_cascade_indent)
            .unwrap(),
        "(x) tail"
    );

    // Malformed `CascadeIndentToTail` with prefixes fails edge validation.
    let malformed = LayoutBlock::consistent(LayoutBreakMode::Space, "(", ")", "(", ")", Vec::new())
        .with_group_binding(GroupBinding::CascadeIndentToTail { extra_indent: 2 });
    assert!(!malformed.has_valid_edge_structure());

    // Overflow and unmatched end return typed `RenderError`s.
    let overflow_block = CodeBlock {
        nodes: vec![
            CodeNode::Indent,
            CodeNode::Layout(
                LayoutBlock::consistent(
                    LayoutBreakMode::Space,
                    "",
                    "",
                    "",
                    "",
                    vec![
                        CodeNode::Layout(LayoutBlock::consistent(
                            LayoutBreakMode::Space,
                            "",
                            "",
                            "",
                            "",
                            vec![
                                CodeNode::Literal("a".to_owned()),
                                CodeNode::SoftBreak,
                                CodeNode::Literal("b".to_owned()),
                            ],
                        )),
                        CodeNode::Literal("c".to_owned()),
                    ],
                )
                .with_group_binding(GroupBinding::CascadeIndentToTail {
                    extra_indent: usize::MAX,
                }),
            ),
            CodeNode::Dedent,
        ],
    };
    assert!(matches!(
        CodeRenderer::new(&java, &imports, 80).render(&overflow_block),
        Err(SigilStitchError::Render {
            source: RenderError::ContinuationIndentOverflow
        })
    ));

    let mut layout_err = LayoutAdapter::new("    ", 80);
    assert!(matches!(
        layout_err.end_cascade_indent_tail(),
        Err(SigilStitchError::Render {
            source: RenderError::UnmatchedLayoutEnd {
                path: RenderPath::Layout,
            }
        })
    ));

    // DirectAdapter walks CascadeBreakToTail (Choice source) and CascadeIndentToTail flat.
    let renderer = CodeRenderer::new(&java, &imports, 80);
    let mut direct = DirectAdapter::new("    ", 80);
    renderer
        .walk_nodes(&choice_cascade.nodes, &mut direct)
        .unwrap();
    assert_eq!(
        direct.finish().unwrap(),
        "void veryLongMethodName(firstArg, secondArg) throws E"
    );

    let mut direct2 = DirectAdapter::new("    ", 80);
    renderer.walk_nodes(&two_level.nodes, &mut direct2).unwrap();
    assert_eq!(direct2.finish().unwrap(), "<T> Map< Key> fnName(a, b)");
}
