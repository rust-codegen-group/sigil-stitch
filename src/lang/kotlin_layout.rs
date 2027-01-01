//! Kotlin-owned structured layout construction.
//!
//! This module owns Kotlin's `+1x` continuation layout matching `ktfmt 0.65.1`
//! in both `--kotlinlang-style` (4-space) and `--google-style` (2-space):
//! coupled `(...)` and `<...>` delimited lists with `IfBroken` trailing commas,
//! `[...]` subscript lists without trailing commas and with attached `]`,
//! 3-tier `: Type`, `= rhs`, supertype `: Base(), Iface`, and `where` clauses,
//! inline-capable annotation groups (`@field:...`, `@JvmInline`, empty/single-line
//! declarations), callable `(A, B) -> Ret` types, function/constructor signatures,
//! and closed-sum case layouts while returning the shared [`CodeBlock`] carrier.

#![deny(deprecated)]

use crate::code_block::CodeBlock;
use crate::code_node::{
    CandidateEdgeWrap, CodeNode, FallbackTemplate, GroupBinding, LayoutBlock, LayoutBreakMode,
    LayoutForceBreak, LeadingCandidateFit, LeadingCandidateTemplate, TrailingCommaPolicy,
};
use crate::error::SigilStitchError;
use crate::lang::layout::{LayoutDelimiters, comma_separated, delimited_coupled, ordered_choice};
use crate::spec::annotation_spec::AnnotationSpec;
use crate::type_name::TypeName;

/// Whether a Kotlin declaration body contains members/statements or is empty (`{}`).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum BodyEmptiness {
    Empty,
    NonEmpty,
}

/// Structured inputs for [`type_declaration_header`].
pub(crate) struct TypeHeaderParts {
    pub(crate) prefix: String,
    pub(crate) type_params: Vec<CodeBlock>,
    pub(crate) primary_ctor_params: Vec<CodeBlock>,
    pub(crate) supertypes: Vec<CodeBlock>,
    pub(crate) where_constraints: Vec<(String, TypeName)>,
    pub(crate) emptiness: BodyEmptiness,
}

/// Structured inputs for [`function_signature`].
pub(crate) struct FunctionSignatureParts<'a> {
    pub(crate) prefix: String,
    pub(crate) type_params: Vec<CodeBlock>,
    pub(crate) name: &'a str,
    pub(crate) params: Vec<CodeBlock>,
    pub(crate) suffixes: &'a [String],
    pub(crate) return_type: Option<TypeName>,
    pub(crate) delegation: Option<CodeBlock>,
    pub(crate) where_constraints: Vec<(String, TypeName)>,
    pub(crate) terminator: &'a str,
}

fn three_tier_prefixed(
    flat_prefix: &str,
    broken_prefix: &str,
    flat_suffix: &str,
    broken_suffix: &str,
    nodes: Vec<CodeNode>,
) -> CodeBlock {
    let broken_wrap = CandidateEdgeWrap::HardLineIndented {
        extra_indent: 1,
        break_before_suffix: false,
    };
    ordered_choice(
        LayoutBreakMode::Space,
        LayoutForceBreak::Automatic,
        vec![
            LeadingCandidateTemplate {
                fit: LeadingCandidateFit::Flat,
                prefix: flat_prefix.to_owned(),
                suffix: flat_suffix.to_owned(),
                edge_wrap: CandidateEdgeWrap::None,
                trailing_separator: None,
            },
            LeadingCandidateTemplate {
                fit: LeadingCandidateFit::AllLinesFlat,
                prefix: broken_prefix.to_owned(),
                suffix: broken_suffix.to_owned(),
                edge_wrap: broken_wrap,
                trailing_separator: None,
            },
        ],
        FallbackTemplate {
            prefix: broken_prefix.to_owned(),
            suffix: broken_suffix.to_owned(),
            edge_wrap: broken_wrap,
            trailing_separator: None,
        },
        nodes,
    )
}

fn group_for_cascade(block: CodeBlock) -> CodeBlock {
    CodeBlock {
        nodes: vec![CodeNode::Layout(LayoutBlock::consistent(
            LayoutBreakMode::Space,
            "",
            "",
            "",
            "",
            block.nodes,
        ))],
    }
}

fn cascade_break_to_sibling(first: CodeBlock, second: CodeBlock) -> CodeBlock {
    let mut combined = first.nodes;
    combined.extend(second.nodes);
    let layout = LayoutBlock::consistent(LayoutBreakMode::Space, "", "", "", "", combined)
        .with_group_binding(GroupBinding::CascadeBreakToTail);
    CodeBlock {
        nodes: vec![CodeNode::Layout(layout)],
    }
}

/// Collect structured annotation specs (formatted with `prefix`) followed by
/// raw annotation blocks in declaration order.
pub(crate) fn collect_annotations(
    specs: &[AnnotationSpec],
    raw: &[CodeBlock],
    prefix: &str,
) -> Result<Vec<CodeBlock>, SigilStitchError> {
    let mut annotations = Vec::with_capacity(specs.len() + raw.len());
    for annotation in specs {
        annotations.push(annotation.emit_with_syntax(prefix, "")?);
    }
    annotations.extend(raw.iter().cloned());
    Ok(annotations)
}

/// Couple an already-grouped leading fragment with a trailing layout choice so
/// breaking the leading group cascades into breaking the tail (used for quoted
/// generic `typealias Name<A, B> = Target` declarations).
pub(crate) fn cascade_break_to_tail(block: CodeBlock) -> CodeBlock {
    let mut nodes = Vec::new();
    for node in block.nodes {
        match node {
            CodeNode::Nested(inner) if !inner.contains_opaque_multiline() => {
                nodes.extend(inner.nodes);
            }
            other => nodes.push(other),
        }
    }
    let layout = LayoutBlock::consistent(LayoutBreakMode::Space, "", "", "", "", nodes)
        .with_group_binding(GroupBinding::CascadeBreakToTail);
    CodeBlock {
        nodes: vec![CodeNode::Layout(layout)],
    }
}

/// Build a Kotlin `<...>` generic type argument list (`Map<K, V>`, `Array<T>`)
/// with `IfBroken` trailing commas.
pub(crate) fn type_arguments(items: Vec<CodeBlock>) -> CodeBlock {
    if items.is_empty() {
        return CodeBlock {
            nodes: vec![CodeNode::Literal("<>".to_owned())],
        };
    }
    delimited_coupled(
        LayoutDelimiters::symmetric("<", ">"),
        LayoutBreakMode::Space,
        TrailingCommaPolicy::IfBroken,
        ",",
        comma_separated(items),
    )
}

/// Build one Kotlin declaration type parameter (`T` or `T : Bound`).
pub(crate) fn type_parameter(name: &str, bound: Option<&TypeName>) -> CodeBlock {
    let mut nodes = vec![CodeNode::Literal(name.to_owned())];
    if let Some(bound) = bound {
        nodes.push(CodeNode::Literal(" : ".to_owned()));
        nodes.push(CodeNode::TypeRef(bound.clone()));
    }
    CodeBlock { nodes }
}

/// Build a Kotlin declaration `<...>` type parameter list (`<T, U : Bound>`).
fn type_parameters(items: Vec<CodeBlock>) -> CodeBlock {
    if items.is_empty() {
        return CodeBlock { nodes: Vec::new() };
    }
    delimited_coupled(
        LayoutDelimiters::symmetric("<", ">"),
        LayoutBreakMode::Space,
        TrailingCommaPolicy::IfBroken,
        ",",
        comma_separated(items),
    )
}

/// Build a Kotlin callable type (`(A, B) -> Ret`), breaking parameter lists
/// cleanly with `IfBroken` trailing commas before the return type overflows.
pub(crate) fn callable(params: Vec<CodeBlock>, return_block: CodeBlock) -> CodeBlock {
    if params.is_empty() {
        let mut nodes = vec![CodeNode::Literal("() -> ".to_owned())];
        nodes.extend(return_block.nodes);
        return CodeBlock { nodes };
    }

    let params_group = delimited_coupled(
        LayoutDelimiters::symmetric("(", ")"),
        LayoutBreakMode::Space,
        TrailingCommaPolicy::IfBroken,
        ",",
        comma_separated(params),
    );
    let mut combined = params_group.nodes;
    combined.push(CodeNode::Literal(" -> ".to_owned()));
    combined.extend(return_block.nodes);
    let coupled = LayoutBlock::consistent(LayoutBreakMode::Space, "", "", "", "", combined)
        .with_group_binding(GroupBinding::AdoptDirectChild);
    CodeBlock {
        nodes: vec![CodeNode::Layout(coupled)],
    }
}

/// Build a Kotlin `(...)` parameter list (`(a: Int, b: String)`) with
/// `IfBroken` trailing commas.
fn parameters(items: Vec<CodeBlock>) -> CodeBlock {
    if items.is_empty() {
        return CodeBlock {
            nodes: vec![CodeNode::Literal("()".to_owned())],
        };
    }
    delimited_coupled(
        LayoutDelimiters::symmetric("(", ")"),
        LayoutBreakMode::Space,
        TrailingCommaPolicy::IfBroken,
        ",",
        comma_separated(items),
    )
}

/// Build a Kotlin `(...)` argument list (used for enum variant constructor
/// arguments) with `IfBroken` trailing commas.
pub(crate) fn arguments(items: Vec<CodeBlock>) -> CodeBlock {
    parameters(items)
}

/// Build a Kotlin `[...]` subscript argument list (`arr[i, j]`) matching
/// `ktfmt 0.65.1` (2-tier: flat `[a, b]` or `+1x` broken `[\n    a,\n    b]`
/// with zero trailing comma and attached closing `]`).
pub(crate) fn subscript_nodes(nodes: Vec<CodeNode>) -> CodeBlock {
    if nodes.is_empty() {
        return CodeBlock {
            nodes: vec![CodeNode::Literal("[]".to_owned())],
        };
    }
    ordered_choice(
        LayoutBreakMode::Space,
        LayoutForceBreak::Automatic,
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
                break_before_suffix: false,
            },
            trailing_separator: None,
        },
        nodes,
    )
}

/// Join single-line-capable annotations and their target declaration with
/// soft breaks inside a `Consistent` group (`@Ann1 @Ann2 decl` when flat,
/// `@Ann1\n@Ann2\ndecl` when the combined line overflows or breaks).
pub(crate) fn with_inline_annotations(
    annotations: Vec<CodeBlock>,
    declaration: CodeBlock,
) -> CodeBlock {
    if annotations.is_empty() {
        return declaration;
    }
    let normalized: Vec<CodeBlock> = annotations
        .into_iter()
        .map(CodeBlock::for_inline_composition)
        .collect();
    if normalized.iter().any(CodeBlock::contains_opaque_multiline) {
        let mut nodes = Vec::new();
        for annotation in normalized {
            nodes.push(CodeNode::Nested(annotation));
            nodes.push(CodeNode::Newline);
        }
        nodes.extend(declaration.nodes);
        return CodeBlock { nodes };
    }
    let mut nodes = Vec::new();
    for annotation in normalized {
        nodes.extend(annotation.nodes);
        nodes.push(CodeNode::SoftBreak);
    }
    nodes.extend(declaration.nodes);
    CodeBlock {
        nodes: vec![CodeNode::Layout(LayoutBlock::consistent(
            LayoutBreakMode::Space,
            "",
            "",
            "",
            "",
            nodes,
        ))],
    }
}

/// Build a 3-tier `: Type` annotation (`: Type` -> `:\n    Type` -> `:\n    WrappedType`).
fn attached_colon_type(type_block: CodeBlock) -> CodeBlock {
    three_tier_prefixed(": ", ":", "", "", type_block.nodes)
}

/// Build a 3-tier `= rhs` expression (` = rhs` -> ` =\n    rhs` -> ` =\n    WrappedRhs`).
pub(crate) fn attached_equals_rhs(rhs: CodeBlock) -> CodeBlock {
    let rhs = rhs.for_inline_composition();
    if rhs.contains_opaque_multiline() {
        return CodeBlock {
            nodes: vec![CodeNode::Literal(" = ".to_owned()), CodeNode::Nested(rhs)],
        };
    }
    three_tier_prefixed(" = ", " =", "", "", rhs.nodes)
}

/// Build a Kotlin typed binding tail (`[prefix][: Type][ = initializer]`).
///
/// When both a type annotation and an initializer are present, breaking after
/// `:` cascades into `=` so `name:\n    Type =\n    init` matches `ktfmt 0.65.1`.
pub(crate) fn typed_binding(
    prefix: CodeBlock,
    ty: Option<TypeName>,
    initializer: Option<CodeBlock>,
) -> CodeBlock {
    let mut nodes = prefix.nodes;
    match (ty, initializer) {
        (None, None) => {}
        (Some(ty), None) => {
            nodes.extend(
                attached_colon_type(CodeBlock {
                    nodes: vec![CodeNode::TypeRef(ty)],
                })
                .nodes,
            );
        }
        (None, Some(init)) => {
            nodes.extend(attached_equals_rhs(init).nodes);
        }
        (Some(ty), Some(init)) => {
            let init = init.for_inline_composition();
            if init.contains_opaque_multiline() {
                nodes.extend(
                    attached_colon_type(CodeBlock {
                        nodes: vec![CodeNode::TypeRef(ty)],
                    })
                    .nodes,
                );
                nodes.push(CodeNode::Literal(" = ".to_owned()));
                nodes.push(CodeNode::Nested(init));
            } else {
                let type_part =
                    three_tier_prefixed(": ", ":", " =", " =", vec![CodeNode::TypeRef(ty)]);
                let init_part = three_tier_prefixed(" ", "", "", "", init.nodes);
                nodes.extend(
                    cascade_break_to_sibling(group_for_cascade(type_part), init_part).nodes,
                );
            }
        }
    }
    CodeBlock { nodes }
}

fn supertype_list_with_suffix(items: Vec<CodeBlock>, suffix: &str) -> CodeBlock {
    if items.is_empty() {
        return if suffix.is_empty() {
            CodeBlock { nodes: Vec::new() }
        } else {
            CodeBlock {
                nodes: vec![CodeNode::Literal(suffix.to_owned())],
            }
        };
    }
    three_tier_prefixed(" : ", " :", suffix, suffix, comma_separated(items))
}

/// Build a Kotlin 3-tier `where` clause:
/// - Tier 1: ` where T : A, U : B<suffix>`
/// - Tier 2: `\n    where T : A, U : B<suffix>`
/// - Tier 3: `\n    where\n        T : A,\n        U : B<suffix>`
fn where_clause(constraints: &[(String, TypeName)], suffix: &str) -> CodeBlock {
    if constraints.is_empty() {
        return if suffix.is_empty() {
            CodeBlock { nodes: Vec::new() }
        } else {
            CodeBlock {
                nodes: vec![CodeNode::Literal(suffix.to_owned())],
            }
        };
    }
    let items: Vec<CodeBlock> = constraints
        .iter()
        .map(|(subject, bound)| CodeBlock {
            nodes: vec![
                CodeNode::Literal(format!("{subject} : ")),
                CodeNode::TypeRef(bound.clone()),
            ],
        })
        .collect();
    let mut body = vec![
        CodeNode::Literal("where".to_owned()),
        CodeNode::Indent,
        CodeNode::SoftBreak,
    ];
    body.extend(comma_separated(items));
    body.push(CodeNode::Dedent);
    three_tier_prefixed(" ", "", suffix, suffix, body)
}

/// Build the opening header of a Kotlin `class`, `data class`, `interface`, or
/// `enum class` declaration, including `<T>`, primary constructor `(...)`,
/// `: Base(), Iface`, `where`, and `{` / `{}`.
pub(crate) fn type_declaration_header(parts: TypeHeaderParts) -> CodeBlock {
    let TypeHeaderParts {
        prefix,
        type_params,
        primary_ctor_params,
        supertypes,
        where_constraints,
        emptiness,
    } = parts;
    let brace_suffix = match emptiness {
        BodyEmptiness::Empty => " {}",
        BodyEmptiness::NonEmpty => " {",
    };

    let mut nodes = vec![CodeNode::Literal(prefix)];
    if !type_params.is_empty() {
        nodes.extend(type_parameters(type_params).nodes);
    }
    if !primary_ctor_params.is_empty() {
        nodes.extend(parameters(primary_ctor_params).nodes);
    }

    match (supertypes.is_empty(), where_constraints.is_empty()) {
        (true, true) => {
            nodes.push(CodeNode::Literal(brace_suffix.to_owned()));
        }
        (false, true) => {
            nodes.extend(supertype_list_with_suffix(supertypes, brace_suffix).nodes);
        }
        (true, false) => {
            nodes.extend(where_clause(&where_constraints, brace_suffix).nodes);
        }
        (false, false) => {
            let supers = supertype_list_with_suffix(supertypes, "");
            let where_block = where_clause(&where_constraints, brace_suffix);
            // Direct Choice cascade: keep `where` inline when supertypes fit
            // on one line (Tier 1 or Tier 2), and force `where` onto its own
            // `+1x` line when supertypes break across multiple lines (Tier 3).
            nodes.extend(cascade_break_to_sibling(supers, where_block).nodes);
        }
    }

    CodeBlock { nodes }
}

/// Build a Kotlin `typealias Name<T> = Target[ where ...]` declaration.
pub(crate) fn typealias_declaration(
    prefix: String,
    type_params: Vec<CodeBlock>,
    target: TypeName,
    where_constraints: &[(String, TypeName)],
) -> CodeBlock {
    let mut nodes = vec![CodeNode::Literal(prefix)];
    let target_rhs = attached_equals_rhs(CodeBlock {
        nodes: vec![CodeNode::TypeRef(target)],
    });
    if type_params.is_empty() {
        nodes.extend(target_rhs.nodes);
    } else {
        nodes.extend(cascade_break_to_sibling(type_parameters(type_params), target_rhs).nodes);
    }
    if !where_constraints.is_empty() {
        nodes.extend(where_clause(where_constraints, "").nodes);
    }
    CodeBlock { nodes }
}

/// Build a Kotlin `value class Name<T>(val value: Target)[ where ...]` declaration.
pub(crate) fn value_class_declaration(
    prefix: String,
    type_params: Vec<CodeBlock>,
    target: TypeName,
    where_constraints: &[(String, TypeName)],
) -> CodeBlock {
    let mut nodes = vec![CodeNode::Literal(prefix)];
    if !type_params.is_empty() {
        nodes.extend(type_parameters(type_params).nodes);
    }
    let param = typed_binding(
        CodeBlock {
            nodes: vec![CodeNode::Literal("val value".to_owned())],
        },
        Some(target),
        None,
    );
    nodes.extend(parameters(vec![param]).nodes);
    if !where_constraints.is_empty() {
        nodes.extend(where_clause(where_constraints, "").nodes);
    }
    CodeBlock { nodes }
}

/// Build a Kotlin function, method, or secondary constructor signature.
pub(crate) fn function_signature(parts: FunctionSignatureParts<'_>) -> CodeBlock {
    let FunctionSignatureParts {
        prefix,
        type_params,
        name,
        params,
        suffixes,
        return_type,
        delegation,
        where_constraints,
        terminator,
    } = parts;

    let mut nodes = vec![CodeNode::Literal(prefix)];
    if !type_params.is_empty() {
        nodes.extend(type_parameters(type_params).nodes);
        nodes.push(CodeNode::Literal(" ".to_owned()));
    }
    nodes.push(CodeNode::Literal(name.to_owned()));

    let has_where = !where_constraints.is_empty();
    let post_params_suffix = if has_where { "" } else { terminator };

    if params.is_empty() {
        nodes.push(CodeNode::Literal("()".to_owned()));
        for suffix in suffixes {
            nodes.push(CodeNode::Literal(format!(" {suffix}")));
        }
        if let Some(return_type) = return_type {
            nodes.extend(
                three_tier_prefixed(
                    ": ",
                    ":",
                    post_params_suffix,
                    post_params_suffix,
                    vec![CodeNode::TypeRef(return_type)],
                )
                .nodes,
            );
        } else if let Some(delegation) = delegation {
            let delegation = delegation.for_inline_composition();
            if delegation.contains_opaque_multiline() {
                nodes.push(CodeNode::Literal(" : ".to_owned()));
                nodes.push(CodeNode::Nested(delegation));
                if !post_params_suffix.is_empty() {
                    nodes.push(CodeNode::Literal(post_params_suffix.to_owned()));
                }
            } else {
                nodes.extend(
                    three_tier_prefixed(
                        " : ",
                        " :",
                        post_params_suffix,
                        post_params_suffix,
                        delegation.nodes,
                    )
                    .nodes,
                );
            }
        } else if !post_params_suffix.is_empty() {
            nodes.push(CodeNode::Literal(post_params_suffix.to_owned()));
        }
    } else {
        let params_group = parameters(params);
        let mut tail_nodes = Vec::new();
        for suffix in suffixes {
            tail_nodes.push(CodeNode::Literal(format!(" {suffix}")));
        }
        if let Some(return_type) = return_type {
            tail_nodes.push(CodeNode::Literal(": ".to_owned()));
            tail_nodes.push(CodeNode::TypeRef(return_type));
        }
        if let Some(delegation) = delegation {
            let delegation = delegation.for_inline_composition();
            tail_nodes.push(CodeNode::Literal(" : ".to_owned()));
            if delegation.contains_opaque_multiline() {
                tail_nodes.push(CodeNode::Nested(delegation));
            } else {
                tail_nodes.extend(delegation.nodes);
            }
        }
        if !post_params_suffix.is_empty() {
            tail_nodes.push(CodeNode::Literal(post_params_suffix.to_owned()));
        }
        if tail_nodes.is_empty() {
            nodes.extend(params_group.nodes);
        } else {
            let mut combined = params_group.nodes;
            combined.extend(tail_nodes);
            let coupled = LayoutBlock::consistent(LayoutBreakMode::Space, "", "", "", "", combined)
                .with_group_binding(GroupBinding::AdoptDirectChild);
            nodes.push(CodeNode::Layout(coupled));
        }
    }

    if has_where {
        nodes.extend(where_clause(&where_constraints, terminator).nodes);
    }

    CodeBlock { nodes }
}

/// Build the opening header of a Kotlin `sealed class Name private constructor() {`
/// (or `{}` when empty), wrapping before `private constructor()` at narrow widths
/// to match `ktfmt 0.65.1`.
pub(crate) fn closed_sum_header(
    visibility: &str,
    name: &str,
    emptiness: BodyEmptiness,
) -> CodeBlock {
    let brace = match emptiness {
        BodyEmptiness::Empty => "{}",
        BodyEmptiness::NonEmpty => "{",
    };
    CodeBlock {
        nodes: vec![CodeNode::Layout(LayoutBlock::consistent(
            LayoutBreakMode::Space,
            "",
            "",
            "",
            "",
            vec![
                CodeNode::Literal(format!("{visibility}sealed class {name}")),
                CodeNode::SoftBreak,
                CodeNode::Literal(format!("private constructor() {brace}")),
            ],
        ))],
    }
}

/// Build a Kotlin sealed closed-sum case (`data object Name : Sum()` or
/// `data class Name(...) : Sum()`).
pub(crate) fn closed_sum_case(
    case_name: &str,
    payload_params: Option<Vec<CodeBlock>>,
    sum_name: &str,
) -> CodeBlock {
    let supertype = supertype_list_with_suffix(
        vec![CodeBlock {
            nodes: vec![CodeNode::Literal(format!("{sum_name}()"))],
        }],
        "",
    );
    let mut nodes = match payload_params {
        None => vec![CodeNode::Literal(format!("data object {case_name}"))],
        Some(items) => {
            let mut nodes = vec![CodeNode::Literal(format!("data class {case_name}"))];
            nodes.extend(parameters(items).nodes);
            nodes
        }
    };
    nodes.extend(supertype.nodes);
    CodeBlock { nodes }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::lang::kotlin::Kotlin;

    #[test]
    fn degenerate_containers_stay_valid_without_panicking() {
        let kt = Kotlin::new();
        assert_eq!(
            type_arguments(vec![]).render_standalone(&kt, 80).unwrap(),
            "<>"
        );
        assert_eq!(
            type_parameters(vec![]).render_standalone(&kt, 80).unwrap(),
            ""
        );
        assert_eq!(parameters(vec![]).render_standalone(&kt, 80).unwrap(), "()");
        assert_eq!(arguments(vec![]).render_standalone(&kt, 80).unwrap(), "()");
        assert_eq!(
            subscript_nodes(vec![]).render_standalone(&kt, 80).unwrap(),
            "[]"
        );
        assert_eq!(
            supertype_list_with_suffix(vec![], "")
                .render_standalone(&kt, 80)
                .unwrap(),
            ""
        );
        assert_eq!(
            supertype_list_with_suffix(vec![], " {}")
                .render_standalone(&kt, 80)
                .unwrap(),
            " {}"
        );
        assert_eq!(
            where_clause(&[], "").render_standalone(&kt, 80).unwrap(),
            ""
        );
        assert_eq!(
            where_clause(&[], " {").render_standalone(&kt, 80).unwrap(),
            " {"
        );
        assert_eq!(
            typed_binding(CodeBlock::of("val x", ()).unwrap(), None, None)
                .render_standalone(&kt, 80)
                .unwrap(),
            "val x"
        );
        assert_eq!(
            with_inline_annotations(vec![], CodeBlock::of("val x: Int", ()).unwrap())
                .render_standalone(&kt, 80)
                .unwrap(),
            "val x: Int"
        );
    }

    #[test]
    fn opaque_multiline_values_are_preserved_verbatim() {
        let kt = Kotlin::new();
        let opaque = CodeBlock::of(
            "%V",
            (crate::code_block::VerbatimStrArg("line1\nline2".to_owned()),),
        )
        .unwrap();
        assert_eq!(
            attached_equals_rhs(opaque.clone())
                .render_standalone(&kt, 12)
                .unwrap(),
            " = \"line1\nline2\""
        );
        let typed = typed_binding(
            CodeBlock::of("val text", ()).unwrap(),
            Some(TypeName::primitive("String")),
            Some(opaque.clone()),
        );
        assert_eq!(
            typed.render_standalone(&kt, 80).unwrap(),
            "val text: String = \"line1\nline2\""
        );
        let annotated = with_inline_annotations(
            vec![opaque.clone()],
            CodeBlock::of("val x: Int", ()).unwrap(),
        );
        assert_eq!(
            annotated.render_standalone(&kt, 80).unwrap(),
            "\"line1\nline2\"\nval x: Int"
        );

        let ctor_empty_opaque = function_signature(FunctionSignatureParts {
            prefix: String::new(),
            type_params: vec![],
            name: "constructor",
            params: vec![],
            suffixes: &[],
            return_type: None,
            delegation: Some(opaque.clone()),
            where_constraints: vec![],
            terminator: " {}",
        });
        assert_eq!(
            ctor_empty_opaque.render_standalone(&kt, 80).unwrap(),
            "constructor() : \"line1\nline2\" {}"
        );

        let ctor_nonempty_opaque = function_signature(FunctionSignatureParts {
            prefix: String::new(),
            type_params: vec![],
            name: "constructor",
            params: vec![CodeBlock::of("x: Int", ()).unwrap()],
            suffixes: &[],
            return_type: None,
            delegation: Some(opaque),
            where_constraints: vec![],
            terminator: " {}",
        });
        assert_eq!(
            ctor_nonempty_opaque.render_standalone(&kt, 80).unwrap(),
            "constructor(\n    x: Int,\n) : \"line1\nline2\" {}"
        );
    }

    #[test]
    fn empty_params_signature_with_suffixes_and_no_terminator_renders_cleanly() {
        let kt = Kotlin::new();
        let sig = function_signature(FunctionSignatureParts {
            prefix: "fun ".to_owned(),
            type_params: vec![],
            name: "ping",
            params: vec![],
            suffixes: &["/* marker */".to_owned()],
            return_type: None,
            delegation: None,
            where_constraints: vec![],
            terminator: "",
        });
        assert_eq!(
            sig.render_standalone(&kt, 80).unwrap(),
            "fun ping() /* marker */"
        );

        let bare_params = function_signature(FunctionSignatureParts {
            prefix: "fun ".to_owned(),
            type_params: vec![],
            name: "ping",
            params: vec![CodeBlock::of("x: Int", ()).unwrap()],
            suffixes: &[],
            return_type: None,
            delegation: None,
            where_constraints: vec![],
            terminator: "",
        });
        assert_eq!(
            bare_params.render_standalone(&kt, 80).unwrap(),
            "fun ping(x: Int)"
        );

        let zero_arg_callable = callable(vec![], CodeBlock::of("Unit", ()).unwrap());
        assert_eq!(
            zero_arg_callable.render_standalone(&kt, 80).unwrap(),
            "() -> Unit"
        );

        let untyped_init = typed_binding(
            CodeBlock::of("val count", ()).unwrap(),
            None,
            Some(CodeBlock::of("computeInitialValue()", ()).unwrap()),
        );
        assert_eq!(
            untyped_init.render_standalone(&kt, 80).unwrap(),
            "val count = computeInitialValue()"
        );
        assert_eq!(
            untyped_init.render_standalone(&kt, 20).unwrap(),
            "val count =\n    computeInitialValue()"
        );

        let constrained_value_class = value_class_declaration(
            "value class Wrapper".to_owned(),
            vec![type_parameter("T", None)],
            TypeName::parameter("T"),
            &[("T".to_owned(), TypeName::primitive("Serializable"))],
        );
        assert_eq!(
            constrained_value_class.render_standalone(&kt, 80).unwrap(),
            "value class Wrapper<T>(val value: T) where T : Serializable"
        );

        let ctor_empty_deleg = function_signature(FunctionSignatureParts {
            prefix: String::new(),
            type_params: vec![],
            name: "constructor",
            params: vec![],
            suffixes: &[],
            return_type: None,
            delegation: Some(CodeBlock::of("this(\"default\")", ()).unwrap()),
            where_constraints: vec![],
            terminator: " {}",
        });
        assert_eq!(
            ctor_empty_deleg.render_standalone(&kt, 80).unwrap(),
            "constructor() : this(\"default\") {}"
        );
        assert_eq!(
            ctor_empty_deleg.render_standalone(&kt, 20).unwrap(),
            "constructor() :\n    this(\"default\") {}"
        );

        let nonempty_with_suffix = function_signature(FunctionSignatureParts {
            prefix: "fun ".to_owned(),
            type_params: vec![],
            name: "ping",
            params: vec![CodeBlock::of("x: Int", ()).unwrap()],
            suffixes: &["/* marker */".to_owned()],
            return_type: None,
            delegation: None,
            where_constraints: vec![],
            terminator: " {}",
        });
        assert_eq!(
            nonempty_with_suffix.render_standalone(&kt, 80).unwrap(),
            "fun ping(x: Int) /* marker */ {}"
        );
    }
}
