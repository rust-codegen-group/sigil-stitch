//! TypeScript-owned structured layout construction.
//!
//! This module owns TypeScript delimiter, trailing-comma, union/intersection,
//! hugging, and declaration-header wrapping policies while returning the shared
//! [`CodeBlock`] carrier. The renderer interprets the resulting grammar-neutral
//! [`LayoutBlock`] capsules without inferring TypeScript syntax from text.

#![deny(deprecated)]

use crate::code_block::CodeBlock;
use crate::code_node::{
    CodeNode, CoupledEdgeShape, GroupBinding, LayoutBlock, LayoutBreakMode, TrailingCommaPolicy,
};
use crate::lang::layout::{
    ChoiceSuffixBreak, LayoutDelimiters, coupled_with_shape, delimited_coupled,
    prefer_inner_choice_first_line,
};
use crate::lang::typescript::TypeScript;
use crate::type_name::TypeName;

/// Semicolon termination style for TypeScript structural object types.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum SemicolonStyle {
    WithSemicolons,
    WithoutSemicolons,
}

impl SemicolonStyle {
    pub(crate) const fn from_lang(lang: &TypeScript) -> Self {
        if lang.uses_semicolons {
            Self::WithSemicolons
        } else {
            Self::WithoutSemicolons
        }
    }
}

/// Whether a TypeScript parameter list ends with a rest parameter (`...rest`).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum RestParameterTail {
    None,
    TrailingRest,
}

/// Whether a single-entry parameter list may hug a structural object body
/// (`fn(options: { ... })` or `(options: { ... }) => void`).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum SingleObjectHug {
    Disabled,
    Enabled,
}

/// Lowered parameter list paired with its TypeScript trailing-comma and hugging
/// policy.
pub(crate) struct ParameterList {
    pub(crate) items: Vec<CodeBlock>,
    pub(crate) rest: RestParameterTail,
    pub(crate) hug: SingleObjectHug,
}

/// Punctuation prefix attaching a TypeScript type to a parameter, property,
/// method return, or callable arrow.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum AttachedPrefix {
    Colon,
    OptionalColon,
    Arrow,
}

impl AttachedPrefix {
    pub(crate) const fn flat(self) -> &'static str {
        match self {
            Self::Colon => ": ",
            Self::OptionalColon => "?: ",
            Self::Arrow => " => ",
        }
    }

    pub(crate) const fn broken(self) -> &'static str {
        match self {
            Self::Colon => ":",
            Self::OptionalColon => "?:",
            Self::Arrow => " =>",
        }
    }
}

/// How a TypeScript generic type argument list should be laid out.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum TypeArgumentStyle {
    /// Single simple or hugging structural-object type argument (`Promise<T>`,
    /// `Promise<{ ... }>`): delimiters stay attached to the argument.
    InlineSingle,
    /// Multi-argument or single compound non-object argument (`Record<K, V>`,
    /// `Promise<Record<K, V>>`, `Promise<(A | B)[]>`).
    Delimited,
}

/// Syntactic context enclosing a flattened TypeScript union (`A | B`).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum UnionContext {
    /// Root of `lower_type_name`: adoptable by an enclosing `=` / `:` group, or
    /// standalone with hanging continuation indentation on subsequent `| ` lines.
    Root,
    /// Direct item inside a delimited container (`Record<K, A | B>`, `[A | B]`).
    DelimitedSlot,
    /// Parenthesized union operand (`(A | B)[]`, `(A | B) & C`).
    ParenthesizedOperand,
    /// Directly attached to an assignment, colon, or arrow owned by the caller.
    AttachedRhs(AttachedPrefix),
}

/// Whether a signature's trailing return clause shares the parameter group's
/// flat-fit check so parameters break before the return type wraps.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum ReturnTailCoupling {
    Independent,
    CoupledWithParameters,
}

/// Classify whether a signature's return type couples with its parameter list.
pub(crate) fn return_tail_coupling(return_type: Option<&TypeName>) -> ReturnTailCoupling {
    match return_type {
        Some(ty) if !is_non_empty_structural_object(ty) => {
            ReturnTailCoupling::CoupledWithParameters
        }
        _ => ReturnTailCoupling::Independent,
    }
}

/// Whether a declaration header belongs to an interface or a class.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum DeclarationHeritageKind {
    Interface,
    Class,
}

/// Returns `true` when flattening nested `Union` / `Optional` nodes yields at
/// least two union branches.
pub(crate) fn is_multi_member_union(type_name: &TypeName) -> bool {
    count_union_members(type_name) >= 2
}

fn count_union_members(type_name: &TypeName) -> usize {
    match type_name {
        TypeName::Union(members) => members.iter().map(count_union_members).sum(),
        TypeName::Optional(inner) => count_union_members(inner) + 1,
        _ => 1,
    }
}

/// Returns `true` for a non-empty [`TypeName::StructuralObject`].
pub(crate) fn is_non_empty_structural_object(type_name: &TypeName) -> bool {
    matches!(type_name, TypeName::StructuralObject(members) if !members.is_empty())
}

/// Classify how a single generic type argument behaves in TypeScript formatting.
pub(crate) fn single_type_argument_style(argument: &TypeName) -> TypeArgumentStyle {
    match argument {
        TypeName::Importable { .. }
        | TypeName::Primitive(_)
        | TypeName::Parameter(_)
        | TypeName::Raw(_)
        | TypeName::StringLiteral(_)
        | TypeName::IntegerLiteral(_)
        | TypeName::StructuralObject(_) => TypeArgumentStyle::InlineSingle,
        TypeName::Array(inner)
        | TypeName::ReadonlyArray(inner)
        | TypeName::AssociatedType { base: inner, .. } => {
            if is_non_empty_structural_object(inner) {
                TypeArgumentStyle::Delimited
            } else {
                single_type_argument_style(inner)
            }
        }
        TypeName::Application { .. }
        | TypeName::Map { .. }
        | TypeName::Union(_)
        | TypeName::Optional(_)
        | TypeName::Intersection(_)
        | TypeName::Tuple(_)
        | TypeName::Callable { .. }
        | TypeName::Pointer(_)
        | TypeName::Slice(_)
        | TypeName::Reference { .. }
        | TypeName::ImplTrait { .. }
        | TypeName::DynTrait { .. }
        | TypeName::Wildcard { .. } => TypeArgumentStyle::Delimited,
    }
}

/// Build a TypeScript generic type argument list (`<A, B>`).
///
/// TypeScript forbids trailing commas in type argument lists, so this always
/// enforces [`TrailingCommaPolicy::Never`].
pub(crate) fn type_arguments(items: Vec<CodeBlock>, style: TypeArgumentStyle) -> CodeBlock {
    if items.is_empty() {
        return CodeBlock {
            nodes: vec![CodeNode::Literal("<>".to_owned())],
        };
    }

    if items.len() == 1 {
        let single = items.into_iter().next().expect("single item exists");
        match style {
            TypeArgumentStyle::InlineSingle => {
                let mut nodes = Vec::with_capacity(single.nodes.len() + 2);
                nodes.push(CodeNode::Literal("<".to_owned()));
                nodes.extend(single.nodes);
                nodes.push(CodeNode::Literal(">".to_owned()));
                return CodeBlock { nodes };
            }
            TypeArgumentStyle::Delimited => {
                return delimited_coupled(
                    LayoutDelimiters::symmetric("<", ">"),
                    LayoutBreakMode::Space,
                    TrailingCommaPolicy::Never,
                    ",",
                    single.nodes,
                );
            }
        }
    }

    delimited_coupled(
        LayoutDelimiters::symmetric("<", ">"),
        LayoutBreakMode::Space,
        TrailingCommaPolicy::Never,
        ",",
        comma_separated(items),
    )
}

/// Build one TypeScript declaration type parameter (`T` or `T extends Bound`).
///
/// Multiple bounds are combined into a semantic [`TypeName::Intersection`]
/// before lowering so union bounds retain required parentheses.
pub(crate) fn type_parameter(name: &str, bounds: &[&TypeName]) -> CodeBlock {
    let mut nodes = vec![CodeNode::Literal(name.to_owned())];
    if !bounds.is_empty() {
        let bound_type = if bounds.len() == 1 {
            bounds[0].clone()
        } else {
            TypeName::intersection(bounds.iter().copied().cloned().collect())
        };
        nodes.extend(type_param_extends_clause(bound_type).nodes);
    }
    CodeBlock { nodes }
}

/// Build a TypeScript declaration type parameter list (`<T, U>`).
pub(crate) fn type_parameters(items: Vec<CodeBlock>) -> CodeBlock {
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

/// Build a type parameter `extends Bound` constraint clause.
pub(crate) fn type_param_extends_clause(bound_type: TypeName) -> CodeBlock {
    let is_union = is_multi_member_union(&bound_type);
    let bound_node = CodeNode::TypeRef(bound_type);
    if is_union {
        adopted_union_rhs(" extends ", " extends", bound_node)
    } else {
        prefer_inner_choice_first_line(
            LayoutDelimiters::asymmetric(" extends ", "", " extends", ""),
            ChoiceSuffixBreak::SameLine,
            None,
            LayoutBreakMode::Space,
            vec![bound_node],
        )
    }
}

/// Build a TypeScript tuple type (`[A, B]`).
pub(crate) fn tuple(items: Vec<CodeBlock>) -> CodeBlock {
    if items.is_empty() {
        return CodeBlock {
            nodes: vec![CodeNode::Literal("[]".to_owned())],
        };
    }
    delimited_coupled(
        LayoutDelimiters::symmetric("[", "]"),
        LayoutBreakMode::Space,
        TrailingCommaPolicy::IfBroken,
        ",",
        comma_separated(items),
    )
}

/// Build a TypeScript function, method, constructor, or callable parameter list.
///
/// Rest parameters forbid a trailing comma in TypeScript (`TS1013`), so
/// [`RestParameterTail::TrailingRest`] forces [`TrailingCommaPolicy::Never`].
pub(crate) fn parameters(list: ParameterList) -> CodeBlock {
    let (block, _) = build_parameters(list);
    block
}

/// Build a parameter list paired with a trailing signature clause (suffixes
/// and return type annotation).
///
/// When `coupling` is [`ReturnTailCoupling::CoupledWithParameters`] and the
/// parameter list uses coupled enclosed delimiters, the outer group probes the
/// flat signature together with `tail` so parameters break before an inner
/// return annotation wraps, while leaving `tail` free to stay flat or wrap
/// independently on the closing `)` line.
pub(crate) fn parameters_with_return(
    list: ParameterList,
    tail: CodeBlock,
    coupling: ReturnTailCoupling,
) -> CodeBlock {
    let (params, is_coupled_enclosed) = build_parameters(list);
    if tail.is_empty() || coupling == ReturnTailCoupling::Independent || !is_coupled_enclosed {
        let mut nodes = params.nodes;
        nodes.extend(tail.nodes);
        return CodeBlock { nodes };
    }

    let mut combined = params.nodes;
    combined.extend(tail.nodes);
    let layout = LayoutBlock::consistent(LayoutBreakMode::Space, "", "", "", "", combined)
        .with_group_binding(GroupBinding::AdoptDirectChild);
    CodeBlock {
        nodes: vec![CodeNode::Layout(layout)],
    }
}

fn build_parameters(list: ParameterList) -> (CodeBlock, bool) {
    let ParameterList { items, rest, hug } = list;
    if items.is_empty() {
        return (
            CodeBlock {
                nodes: vec![CodeNode::Literal("()".to_owned())],
            },
            false,
        );
    }
    if items.len() == 1 && hug == SingleObjectHug::Enabled && rest == RestParameterTail::None {
        let single = items.into_iter().next().expect("single parameter exists");
        let mut nodes = Vec::with_capacity(single.nodes.len() + 2);
        nodes.push(CodeNode::Literal("(".to_owned()));
        nodes.extend(single.nodes);
        nodes.push(CodeNode::Literal(")".to_owned()));
        return (CodeBlock { nodes }, false);
    }
    let trailing_comma = match rest {
        RestParameterTail::TrailingRest => TrailingCommaPolicy::Never,
        RestParameterTail::None => TrailingCommaPolicy::IfBroken,
    };
    (
        delimited_coupled(
            LayoutDelimiters::symmetric("(", ")"),
            LayoutBreakMode::Space,
            trailing_comma,
            ",",
            comma_separated(items),
        ),
        true,
    )
}

/// Build a TypeScript structural object type (`{ a: string; b: number }`).
///
/// When semicolons are disabled, flat single-line objects still separate
/// members with `"; "` for valid syntax while broken multiline objects omit
/// member semicolons completely.
pub(crate) fn structural_object(members: Vec<CodeBlock>, semicolons: SemicolonStyle) -> CodeBlock {
    if members.is_empty() {
        return CodeBlock {
            nodes: vec![CodeNode::Literal("{}".to_owned())],
        };
    }
    match semicolons {
        SemicolonStyle::WithSemicolons => {
            let mut nodes = Vec::new();
            for (index, member) in members.into_iter().enumerate() {
                if index > 0 {
                    nodes.push(CodeNode::Literal(";".to_owned()));
                    nodes.push(CodeNode::SoftBreak);
                }
                nodes.extend(member.nodes);
            }
            delimited_coupled(
                LayoutDelimiters::asymmetric("{ ", " }", "{", "}"),
                LayoutBreakMode::Space,
                TrailingCommaPolicy::IfBroken,
                ";",
                nodes,
            )
        }
        SemicolonStyle::WithoutSemicolons => {
            let mut nodes = Vec::new();
            for (index, member) in members.into_iter().enumerate() {
                if index > 0 {
                    nodes.push(CodeNode::SoftBreak);
                }
                nodes.extend(member.nodes);
            }
            let layout =
                LayoutBlock::consistent(LayoutBreakMode::Space, "{ ", " }", "{", "}", nodes)
                    .with_custom_flat_break("; ")
                    .with_coupled_edges();
            CodeBlock {
                nodes: vec![CodeNode::Layout(layout)],
            }
        }
    }
}

/// Build a flattened TypeScript union (`A | B`).
pub(crate) fn union(members: Vec<CodeBlock>, context: UnionContext) -> CodeBlock {
    if members.len() <= 1 {
        return members
            .into_iter()
            .next()
            .unwrap_or(CodeBlock { nodes: Vec::new() });
    }

    if context == UnionContext::Root {
        let mut iter = members.into_iter();
        let first = iter.next().expect("multi-member union has first branch");
        let mut nodes = Vec::new();
        nodes.push(CodeNode::Nested(first));
        for member in iter {
            nodes.push(CodeNode::SoftBreak);
            nodes.push(CodeNode::Literal("| ".to_owned()));
            nodes.push(CodeNode::Indent);
            nodes.extend(member.nodes);
            nodes.push(CodeNode::Dedent);
        }
        return coupled_with_shape(
            LayoutDelimiters::EMPTY,
            LayoutBreakMode::Space,
            CoupledEdgeShape::HangingContinuation,
            nodes,
        );
    }

    let mut nodes = Vec::new();
    for (index, member) in members.into_iter().enumerate() {
        if index > 0 {
            nodes.push(CodeNode::SoftBreak);
            nodes.push(CodeNode::Literal("| ".to_owned()));
        }
        nodes.push(CodeNode::Indent);
        nodes.extend(member.nodes);
        nodes.push(CodeNode::Dedent);
    }

    match context {
        UnionContext::Root => unreachable!("handled above"),
        UnionContext::DelimitedSlot => coupled_with_shape(
            LayoutDelimiters::EMPTY,
            LayoutBreakMode::Space,
            CoupledEdgeShape::InlineLeading {
                broken_leading_prefix: "| ".to_owned(),
            },
            nodes,
        ),
        UnionContext::ParenthesizedOperand => coupled_with_shape(
            LayoutDelimiters::symmetric("(", ")"),
            LayoutBreakMode::Space,
            CoupledEdgeShape::Enclosed {
                broken_leading_prefix: "| ".to_owned(),
            },
            nodes,
        ),
        UnionContext::AttachedRhs(prefix) => coupled_with_shape(
            LayoutDelimiters::asymmetric(prefix.flat(), "", prefix.broken(), ""),
            LayoutBreakMode::Space,
            CoupledEdgeShape::IndentedOpen {
                broken_leading_prefix: "| ".to_owned(),
            },
            nodes,
        ),
    }
}

/// Build a flattened TypeScript intersection (`A & B & C`).
pub(crate) fn intersection(members: Vec<CodeBlock>) -> CodeBlock {
    if members.len() <= 1 {
        return members
            .into_iter()
            .next()
            .unwrap_or(CodeBlock { nodes: Vec::new() });
    }
    let mut nodes = Vec::new();
    let mut iter = members.into_iter();
    if let Some(first) = iter.next() {
        nodes.extend(first.nodes);
    }
    nodes.push(CodeNode::Literal(" &".to_owned()));
    nodes.push(CodeNode::Indent);
    for (index, member) in iter.enumerate() {
        if index > 0 {
            nodes.push(CodeNode::Literal(" &".to_owned()));
        }
        nodes.push(CodeNode::SoftBreak);
        nodes.extend(member.nodes);
    }
    nodes.push(CodeNode::Dedent);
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

/// Build the `= Target` right-hand side of a TypeScript type alias.
pub(crate) fn type_alias_rhs(target_type: &TypeName) -> CodeBlock {
    let rhs_node = CodeNode::TypeRef(target_type.clone());
    if is_multi_member_union(target_type) {
        adopted_union_rhs(" = ", " =", rhs_node)
    } else {
        prefer_inner_choice_first_line(
            LayoutDelimiters::asymmetric(" = ", "", " =", ""),
            ChoiceSuffixBreak::SameLine,
            None,
            LayoutBreakMode::Space,
            vec![rhs_node],
        )
    }
}

/// Build a `: Type` annotation for fields, parameters, returns, and accessors.
pub(crate) fn type_annotation(type_name: &TypeName) -> CodeBlock {
    let type_node = CodeNode::TypeRef(type_name.clone());
    if is_multi_member_union(type_name) {
        adopted_union_rhs(": ", ":", type_node)
    } else {
        CodeBlock {
            nodes: vec![CodeNode::Literal(": ".to_owned()), type_node],
        }
    }
}

/// Build a `= initializer` clause for fields and parameter default values.
pub(crate) fn field_initializer(init_block: CodeBlock) -> CodeBlock {
    if init_block.contains_opaque_multiline() {
        CodeBlock {
            nodes: vec![
                CodeNode::Literal(" = ".to_owned()),
                CodeNode::Nested(init_block),
            ],
        }
    } else {
        prefer_inner_choice_first_line(
            LayoutDelimiters::asymmetric(" = ", "", " =", ""),
            ChoiceSuffixBreak::SameLine,
            None,
            LayoutBreakMode::Space,
            vec![CodeNode::Nested(init_block)],
        )
    }
}

/// Build the opening header line(s) of a TypeScript `interface` or `class`
/// declaration, including type parameters, `extends`, `implements`, and `{`.
pub(crate) fn declaration_header(
    kind: DeclarationHeritageKind,
    prefix: CodeBlock,
    type_params: Option<CodeBlock>,
    extends: Vec<CodeBlock>,
    implements: Vec<CodeBlock>,
) -> CodeBlock {
    let mut nodes = prefix.nodes;
    let heritage_count = extends.len() + implements.len();
    if heritage_count <= 1 {
        if let Some(params) = type_params {
            nodes.extend(params.nodes);
        }
        if let Some(base) = extends.into_iter().next() {
            nodes.push(CodeNode::Literal(" extends ".to_owned()));
            nodes.extend(base.nodes);
        }
        if let Some(implemented) = implements.into_iter().next() {
            nodes.push(CodeNode::Literal(" implements ".to_owned()));
            nodes.extend(implemented.nodes);
        }
        nodes.push(CodeNode::Literal(" {".to_owned()));
        return CodeBlock { nodes };
    }

    let mut heritage_nodes = Vec::new();
    if !extends.is_empty() {
        heritage_nodes.extend(heritage_clause("extends", extends).nodes);
    }
    if !implements.is_empty() {
        if !heritage_nodes.is_empty() {
            heritage_nodes.push(CodeNode::SoftBreak);
        }
        heritage_nodes.extend(heritage_clause("implements", implements).nodes);
    }

    let mut body = Vec::new();
    if let Some(params) = type_params {
        body.extend(params.nodes);
    }
    body.push(CodeNode::Indent);
    body.push(CodeNode::SoftBreak);
    body.extend(heritage_nodes);
    body.push(CodeNode::Dedent);

    let (flat_suffix, broken_suffix) = match kind {
        DeclarationHeritageKind::Interface => (" {", " {"),
        DeclarationHeritageKind::Class => (" {", "\n{"),
    };
    nodes.push(CodeNode::Layout(LayoutBlock::consistent(
        LayoutBreakMode::Space,
        "",
        flat_suffix,
        "",
        broken_suffix,
        body,
    )));
    CodeBlock { nodes }
}

fn adopted_union_rhs(flat_prefix: &str, broken_prefix: &str, rhs_node: CodeNode) -> CodeBlock {
    let layout = LayoutBlock::consistent(
        LayoutBreakMode::Space,
        flat_prefix,
        "",
        broken_prefix,
        "",
        vec![rhs_node],
    )
    .with_coupled_shape(CoupledEdgeShape::IndentedOpen {
        broken_leading_prefix: "| ".to_owned(),
    })
    .with_group_binding(GroupBinding::AdoptDirectChild);
    CodeBlock {
        nodes: vec![CodeNode::Layout(layout)],
    }
}

fn heritage_clause(keyword: &str, items: Vec<CodeBlock>) -> CodeBlock {
    if items.len() == 1 {
        let single = items.into_iter().next().expect("single heritage type");
        let mut nodes = Vec::with_capacity(single.nodes.len() + 1);
        nodes.push(CodeNode::Literal(format!("{keyword} ")));
        nodes.extend(single.nodes);
        return CodeBlock { nodes };
    }
    let flat_prefix = format!("{keyword} ");
    coupled_with_shape(
        LayoutDelimiters::asymmetric(&flat_prefix, "", keyword, ""),
        LayoutBreakMode::Space,
        CoupledEdgeShape::IndentedOpen {
            broken_leading_prefix: String::new(),
        },
        comma_separated(items),
    )
}

fn comma_separated(items: Vec<CodeBlock>) -> Vec<CodeNode> {
    let item_count = items.len();
    let mut nodes = Vec::new();
    for (index, item) in items.into_iter().enumerate() {
        if index > 0 {
            nodes.push(CodeNode::SoftBreak);
        }
        nodes.extend(item.nodes);
        if index + 1 < item_count {
            nodes.push(CodeNode::Literal(",".to_owned()));
        }
    }
    nodes
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn degenerate_containers_stay_valid_without_panicking() {
        let ts = TypeScript::new();
        assert_eq!(
            type_arguments(vec![], TypeArgumentStyle::Delimited)
                .render_standalone(&ts, 80)
                .unwrap(),
            "<>"
        );
        assert_eq!(
            type_parameters(vec![]).render_standalone(&ts, 80).unwrap(),
            ""
        );
        assert_eq!(tuple(vec![]).render_standalone(&ts, 80).unwrap(), "[]");
        assert_eq!(
            parameters(ParameterList {
                items: vec![],
                rest: RestParameterTail::None,
                hug: SingleObjectHug::Disabled,
            })
            .render_standalone(&ts, 80)
            .unwrap(),
            "()"
        );
        assert_eq!(
            structural_object(vec![], SemicolonStyle::WithoutSemicolons)
                .render_standalone(&ts, 80)
                .unwrap(),
            "{}"
        );
        assert_eq!(
            union(vec![], UnionContext::Root)
                .render_standalone(&ts, 80)
                .unwrap(),
            ""
        );
        assert_eq!(
            union(
                vec![CodeBlock::of("string", ()).unwrap()],
                UnionContext::Root
            )
            .render_standalone(&ts, 80)
            .unwrap(),
            "string"
        );
        assert_eq!(intersection(vec![]).render_standalone(&ts, 80).unwrap(), "");
        assert_eq!(
            intersection(vec![CodeBlock::of("string", ()).unwrap()])
                .render_standalone(&ts, 80)
                .unwrap(),
            "string"
        );
    }

    #[test]
    fn single_member_union_is_not_classified_as_multi_member() {
        let single = TypeName::union(vec![TypeName::primitive("string")]);
        assert!(!is_multi_member_union(&single));

        let optional = TypeName::optional(TypeName::primitive("string"));
        assert!(is_multi_member_union(&optional));

        let nested = TypeName::union(vec![
            TypeName::primitive("string"),
            TypeName::union(vec![
                TypeName::primitive("number"),
                TypeName::primitive("boolean"),
            ]),
        ]);
        assert!(is_multi_member_union(&nested));
    }

    #[test]
    fn field_initializer_preserves_opaque_multiline_strings() {
        let ts = TypeScript::new();
        let opaque = CodeBlock::of(
            "%V",
            (crate::code_block::VerbatimStrArg("line1\nline2".to_owned()),),
        )
        .unwrap();
        let block = field_initializer(opaque);
        assert_eq!(
            block.render_standalone(&ts, 12).unwrap(),
            " = `line1\nline2`"
        );
    }

    #[test]
    fn single_type_argument_style_classifies_arrays_and_associated_types_recursively() {
        assert_eq!(
            single_type_argument_style(&TypeName::array(TypeName::primitive("string"))),
            TypeArgumentStyle::InlineSingle
        );
        assert_eq!(
            single_type_argument_style(&TypeName::array(TypeName::union(vec![
                TypeName::primitive("Alpha"),
                TypeName::primitive("Beta"),
            ]))),
            TypeArgumentStyle::Delimited
        );
        assert_eq!(
            single_type_argument_style(&TypeName::array(TypeName::structural_object(vec![
                crate::type_name::StructuralObjectMember::property(
                    "id",
                    TypeName::primitive("string"),
                ),
            ]))),
            TypeArgumentStyle::Delimited
        );
        assert_eq!(
            single_type_argument_style(&TypeName::associated_type(
                TypeName::primitive("Config"),
                None,
                "port",
            )),
            TypeArgumentStyle::InlineSingle
        );
    }

    #[test]
    fn declaration_header_handles_single_and_multi_clause_heritage() {
        let ts = TypeScript::new();
        let single_impl = declaration_header(
            DeclarationHeritageKind::Class,
            CodeBlock::of("export class Service", ()).unwrap(),
            None,
            vec![],
            vec![CodeBlock::of("Runnable", ()).unwrap()],
        );
        assert_eq!(
            single_impl.render_standalone(&ts, 20).unwrap(),
            "export class Service implements Runnable {"
        );

        let multi_extends = declaration_header(
            DeclarationHeritageKind::Interface,
            CodeBlock::of("export interface Repo", ()).unwrap(),
            None,
            vec![
                CodeBlock::of("BaseRepo", ()).unwrap(),
                CodeBlock::of("Auditable", ()).unwrap(),
            ],
            vec![],
        );
        assert_eq!(
            multi_extends.render_standalone(&ts, 30).unwrap(),
            "export interface Repo\n  extends\n    BaseRepo,\n    Auditable {"
        );
    }
}
