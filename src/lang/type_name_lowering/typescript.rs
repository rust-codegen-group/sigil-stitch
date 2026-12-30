#![deny(deprecated)]

use crate::code_block::CodeBlock;
use crate::error::SigilStitchError;
use crate::lang::type_lowering::typescript::is_identifier;
use crate::lang::typescript::TypeScript;
use crate::lang::typescript_layout::{
    self, AttachedPrefix, ParameterList, RestParameterTail, SemicolonStyle, SingleObjectHug,
    TypeArgumentStyle, UnionContext,
};
use crate::spec::where_spec::{CallableParam, CallableParamPresence, TypeArgument};
use crate::type_name::{StructuralObjectMember, StructuralObjectMemberPresence, TypeName};
use crate::type_name_lowering::structure::{
    concat, literal, name, qualified, string_literal, surround, terminal,
};

fn lower_qualified(module: &str, imported_name: &str) -> Result<CodeBlock, SigilStitchError> {
    if !module.split('.').all(is_identifier) || !is_identifier(imported_name) {
        return Err(unsupported(
            "TypeScript qualified references require a namespace identifier path and one member identifier",
        ));
    }
    // These tokens start other type forms instead of a namespace reference.
    // Later path segments are IdentifierNames and may use these spellings.
    if matches!(
        module.split('.').next(),
        Some(
            "this"
                | "typeof"
                | "import"
                | "keyof"
                | "unique"
                | "readonly"
                | "infer"
                | "void"
                | "null"
                | "true"
                | "false"
                | "new"
        )
    ) {
        return Err(unsupported(
            "TypeScript qualified reference root starts a different type form",
        ));
    }
    Ok(qualified(module, ".", imported_name))
}

fn prefix(prefix: &str, inner: CodeBlock) -> CodeBlock {
    concat([literal(prefix), inner])
}

fn postfix(inner: CodeBlock, suffix: &str) -> CodeBlock {
    concat([inner, literal(suffix)])
}

fn associated_index(base: CodeBlock, member: &str) -> CodeBlock {
    concat([base, literal("["), string_literal(member), literal("]")])
}

fn unsupported(reason: &str) -> SigilStitchError {
    super::unsupported_type_name("ts", reason)
}

fn integer_literal(value: &str) -> Result<CodeBlock, SigilStitchError> {
    // Parsing alone may round the supplied integer. Fixed-point formatting with
    // zero fractional digits recovers the full decimal value of the finite
    // binary64 integer, unlike shortest-round-trip Display. Compare it with the
    // original canonical text before emitting that text unchanged.
    if !value
        .parse::<f64>()
        .is_ok_and(|number| number.is_finite() && format!("{number:.0}") == value)
    {
        return Err(unsupported(
            "integer singleton value is not exactly representable as a TypeScript number",
        ));
    }
    Ok(literal(value))
}

#[derive(Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
enum Precedence {
    Function,
    Union,
    Intersection,
    Literal,
    Postfix,
    Primary,
}

fn precedence(type_name: &TypeName) -> Precedence {
    match type_name {
        TypeName::Callable { .. } => Precedence::Function,
        TypeName::Union(_) | TypeName::Optional(_) => Precedence::Union,
        TypeName::Intersection(_) => Precedence::Intersection,
        TypeName::StringLiteral(_) | TypeName::IntegerLiteral(_) => Precedence::Literal,
        TypeName::Array(_) | TypeName::ReadonlyArray(_) | TypeName::AssociatedType { .. } => {
            Precedence::Postfix
        }
        _ => Precedence::Primary,
    }
}

enum UnionLeaf<'a> {
    Type(&'a TypeName),
    Null,
}

fn collect_union_leaves<'a>(type_name: &'a TypeName, leaves: &mut Vec<UnionLeaf<'a>>) {
    match type_name {
        TypeName::Union(members) => {
            for member in members {
                collect_union_leaves(member, leaves);
            }
        }
        TypeName::Optional(inner) => {
            collect_union_leaves(inner, leaves);
            leaves.push(UnionLeaf::Null);
        }
        other => leaves.push(UnionLeaf::Type(other)),
    }
}

fn collect_intersection_members<'a>(type_name: &'a TypeName, members: &mut Vec<&'a TypeName>) {
    if let TypeName::Intersection(items) = type_name {
        for item in items {
            collect_intersection_members(item, members);
        }
    } else {
        members.push(type_name);
    }
}

fn lower_union(
    lang: &TypeScript,
    type_name: &TypeName,
    context: UnionContext,
) -> Result<CodeBlock, SigilStitchError> {
    let mut leaves = Vec::new();
    collect_union_leaves(type_name, &mut leaves);
    let rendered = leaves
        .into_iter()
        .map(|leaf| match leaf {
            UnionLeaf::Type(member) => lower_at(lang, member, Precedence::Union),
            UnionLeaf::Null => Ok(literal("null")),
        })
        .collect::<Result<Vec<_>, _>>()?;
    Ok(typescript_layout::union(rendered, context))
}

fn lower_intersection(
    lang: &TypeScript,
    type_name: &TypeName,
) -> Result<CodeBlock, SigilStitchError> {
    let mut members = Vec::new();
    collect_intersection_members(type_name, &mut members);
    let rendered = members
        .into_iter()
        .map(|member| lower_at(lang, member, Precedence::Intersection))
        .collect::<Result<Vec<_>, _>>()?;
    Ok(typescript_layout::intersection(rendered))
}

fn lower_slot(lang: &TypeScript, type_name: &TypeName) -> Result<CodeBlock, SigilStitchError> {
    if typescript_layout::is_multi_member_union(type_name) {
        lower_union(lang, type_name, UnionContext::DelimitedSlot)
    } else {
        lower_at(lang, type_name, Precedence::Function)
    }
}

fn lower_attached_type(
    lang: &TypeScript,
    type_name: &TypeName,
    prefix: AttachedPrefix,
) -> Result<CodeBlock, SigilStitchError> {
    if typescript_layout::is_multi_member_union(type_name) {
        lower_union(lang, type_name, UnionContext::AttachedRhs(prefix))
    } else {
        Ok(concat([
            literal(prefix.flat()),
            lower_at(lang, type_name, Precedence::Function)?,
        ]))
    }
}

fn lower_at(
    lang: &TypeScript,
    type_name: &TypeName,
    minimum_precedence: Precedence,
) -> Result<CodeBlock, SigilStitchError> {
    if precedence(type_name) < minimum_precedence {
        if typescript_layout::is_multi_member_union(type_name) {
            return lower_union(lang, type_name, UnionContext::ParenthesizedOperand);
        }
        return Ok(surround("(", lower_unparenthesized(lang, type_name)?, ")"));
    }
    lower_unparenthesized(lang, type_name)
}

fn supports_generic_application(type_name: &TypeName) -> bool {
    matches!(
        type_name,
        TypeName::Importable { .. }
            | TypeName::Primitive(_)
            | TypeName::Raw(_)
            | TypeName::Parameter(_)
    )
}

fn lower_unparenthesized(
    lang: &TypeScript,
    type_name: &TypeName,
) -> Result<CodeBlock, SigilStitchError> {
    Ok(match type_name {
        TypeName::Importable {
            module,
            name,
            qualified: true,
            ..
        } => lower_qualified(module, name)?,
        TypeName::Importable { .. } | TypeName::Primitive(_) | TypeName::Raw(_) => {
            terminal(type_name)
        }
        TypeName::Application { arguments, .. } if arguments.is_empty() => {
            return Err(unsupported(
                "TypeScript type argument lists must not be empty",
            ));
        }
        TypeName::Array(inner) => postfix(lower_at(lang, inner, Precedence::Postfix)?, "[]"),
        TypeName::ReadonlyArray(inner) => prefix(
            "readonly ",
            postfix(lower_at(lang, inner, Precedence::Postfix)?, "[]"),
        ),
        TypeName::Application { base, arguments } if supports_generic_application(base) => {
            let mut single_value = None;
            let mut rendered = Vec::with_capacity(arguments.len());
            for argument in arguments {
                match argument {
                    TypeArgument::Single(value) => {
                        if arguments.len() == 1 {
                            single_value = Some(value);
                        }
                        rendered.push(lower_slot(lang, value)?);
                    }
                    TypeArgument::Expansion { .. } => {
                        return Err(unsupported(
                            "TypeScript has no expansion syntax in a generic argument list",
                        ));
                    }
                }
            }
            let style = match single_value {
                Some(value) => typescript_layout::single_type_argument_style(value),
                None => TypeArgumentStyle::Delimited,
            };
            concat([
                lower_at(lang, base, Precedence::Postfix)?,
                typescript_layout::type_arguments(rendered, style),
            ])
        }
        TypeName::Application { .. } => {
            Err(unsupported("TypeScript application requires a named base"))?
        }
        TypeName::Parameter(name) => literal(name.clone()),
        TypeName::Union(_) | TypeName::Optional(_) => {
            lower_union(lang, type_name, UnionContext::Root)?
        }
        TypeName::Intersection(_) => lower_intersection(lang, type_name)?,
        TypeName::Pointer(_) => Err(unsupported("TypeScript has no pointer type expression"))?,
        TypeName::Slice(_) => Err(unsupported(
            "TypeScript has no slice type distinct from an array",
        ))?,
        TypeName::Map { key, value } => concat([
            literal("Record"),
            typescript_layout::type_arguments(
                vec![lower_slot(lang, key)?, lower_slot(lang, value)?],
                TypeArgumentStyle::Delimited,
            ),
        ]),
        TypeName::Tuple(elements) => typescript_layout::tuple(
            elements
                .iter()
                .map(|element| lower_slot(lang, element))
                .collect::<Result<_, _>>()?,
        ),
        TypeName::Reference { .. } => {
            Err(unsupported("TypeScript has no reference type modifier"))?
        }
        TypeName::Callable {
            parameters,
            returns,
        } => lower_callable_signature(lang, parameters, returns, AttachedPrefix::Arrow)?,
        TypeName::StructuralObject(members) => lower_structural_object(lang, members)?,
        TypeName::AssociatedType {
            base,
            qualifier: None,
            member,
        } => associated_index(lower_at(lang, base, Precedence::Postfix)?, member),
        TypeName::AssociatedType {
            qualifier: Some(_), ..
        } => Err(unsupported(
            "TypeScript indexed-access types do not preserve a separate qualifier",
        ))?,
        TypeName::ImplTrait { .. } => Err(unsupported(
            "TypeScript has no opaque impl-trait type expression",
        ))?,
        TypeName::DynTrait { .. } => Err(unsupported(
            "TypeScript has no dynamic-trait type expression",
        ))?,
        TypeName::Wildcard { .. } => {
            Err(unsupported("TypeScript has no wildcard type expression"))?
        }
        TypeName::StringLiteral(value) => string_literal(value.clone()),
        TypeName::IntegerLiteral(value) => integer_literal(value)?,
    })
}

fn lower_callable_return_clause(
    lang: &TypeScript,
    returns: &[TypeName],
    prefix: AttachedPrefix,
) -> Result<CodeBlock, SigilStitchError> {
    match returns {
        [] => Ok(concat([literal(prefix.flat()), literal("void")])),
        [return_type] => lower_attached_type(lang, return_type, prefix),
        _ => Err(unsupported(
            "TypeScript supports at most one callable return slot",
        )),
    }
}

fn lower_callable_signature(
    lang: &TypeScript,
    parameters: &[CallableParam],
    returns: &[TypeName],
    return_prefix: AttachedPrefix,
) -> Result<CodeBlock, SigilStitchError> {
    let parameter_list = lower_callable_parameter_items(lang, parameters)?;
    let tail = lower_callable_return_clause(lang, returns, return_prefix)?;
    let coupling = typescript_layout::return_tail_coupling(returns.first());
    Ok(typescript_layout::parameters_with_return(
        parameter_list,
        tail,
        coupling,
    ))
}

fn lower_callable_parameter_items(
    lang: &TypeScript,
    parameters: &[CallableParam],
) -> Result<ParameterList, SigilStitchError> {
    let mut labels = std::collections::HashSet::new();
    for parameter in parameters {
        let label = match parameter {
            CallableParam::Single { name, .. }
            | CallableParam::Repeated { name, .. }
            | CallableParam::Expansion { name, .. } => name,
        };
        if let Some(label) = label
            && (!is_identifier(label)
                || crate::lang::typescript::TS_RESERVED.contains(&label.as_str())
                || !labels.insert(label.clone()))
        {
            return Err(unsupported(
                "TypeScript callable labels must be distinct identifiers",
            ));
        }
    }
    let mut optional_seen = false;
    let mut rest_seen = false;
    for (index, parameter) in parameters.iter().enumerate() {
        match parameter {
            CallableParam::Single { presence, .. } => {
                if rest_seen || (optional_seen && *presence == CallableParamPresence::Required) {
                    return Err(unsupported(
                        "TypeScript callable parameter order is not representable",
                    ));
                }
                optional_seen |= *presence == CallableParamPresence::Optional;
            }
            CallableParam::Repeated { .. } | CallableParam::Expansion { .. } => {
                if rest_seen || index + 1 != parameters.len() {
                    return Err(unsupported(
                        "TypeScript callable rest parameters must be final",
                    ));
                }
                rest_seen = true;
            }
        }
    }

    let rest_tail = if rest_seen {
        RestParameterTail::TrailingRest
    } else {
        RestParameterTail::None
    };
    let hug = match parameters {
        [CallableParam::Single { type_name, .. }]
            if typescript_layout::is_non_empty_structural_object(type_name) =>
        {
            SingleObjectHug::Enabled
        }
        _ => SingleObjectHug::Disabled,
    };

    let params = parameters
        .iter()
        .enumerate()
        .map(|(index, parameter)| {
            let mut generated = format!("arg{index}");
            while labels.contains(&generated) {
                generated.push('_');
            }
            labels.insert(generated.clone());
            match parameter {
                CallableParam::Single {
                    name: label,
                    type_name,
                    presence,
                } => {
                    let label = label.clone().unwrap_or_else(|| generated.clone());
                    let prefix = match presence {
                        CallableParamPresence::Optional => AttachedPrefix::OptionalColon,
                        CallableParamPresence::Required => AttachedPrefix::Colon,
                    };
                    Ok(concat([
                        name(label),
                        lower_attached_type(lang, type_name, prefix)?,
                    ]))
                }
                CallableParam::Repeated {
                    name: label,
                    element_type,
                } => {
                    let label = label.clone().unwrap_or_else(|| generated.clone());
                    Ok(concat([
                        literal("..."),
                        name(label),
                        literal(": "),
                        lower_at(lang, element_type, Precedence::Postfix)?,
                        literal("[]"),
                    ]))
                }
                CallableParam::Expansion {
                    name: label,
                    pattern,
                } => {
                    let label = label.clone().unwrap_or_else(|| generated.clone());
                    Ok(concat([
                        literal("..."),
                        name(label),
                        lower_attached_type(lang, pattern, AttachedPrefix::Colon)?,
                    ]))
                }
            }
        })
        .collect::<Result<Vec<_>, SigilStitchError>>()?;

    Ok(ParameterList {
        items: params,
        rest: rest_tail,
        hug,
    })
}

fn lower_member_name(member_name: &str) -> CodeBlock {
    if is_identifier(member_name) {
        literal(member_name)
    } else {
        string_literal(member_name)
    }
}

fn lower_method_name(method_name: &str) -> CodeBlock {
    // TypeScript parses `{ new(): T }` as a construct signature; quote `new`
    // in method position so both required and optional forms remain methods.
    if method_name == "new" {
        string_literal(method_name)
    } else {
        lower_member_name(method_name)
    }
}

fn lower_structural_object(
    lang: &TypeScript,
    members: &[StructuralObjectMember],
) -> Result<CodeBlock, SigilStitchError> {
    if members.is_empty() {
        return Ok(literal("{}"));
    }
    let mut seen_names = std::collections::HashSet::new();
    let mut lowered_members = Vec::with_capacity(members.len());
    for member in members {
        let member_name = match member {
            StructuralObjectMember::Property { name, .. }
            | StructuralObjectMember::Method { name, .. } => name.as_str(),
        };
        if !seen_names.insert(member_name) {
            return Err(unsupported(
                "TypeScript structural object members must have distinct names",
            ));
        }
        let lowered = match member {
            StructuralObjectMember::Property {
                name,
                type_name,
                presence,
                readonly,
            } => {
                let mut parts = Vec::new();
                if *readonly {
                    parts.push(literal("readonly "));
                }
                parts.push(lower_member_name(name));
                let prefix = match presence {
                    StructuralObjectMemberPresence::Optional => AttachedPrefix::OptionalColon,
                    StructuralObjectMemberPresence::Required => AttachedPrefix::Colon,
                };
                parts.push(lower_attached_type(lang, type_name, prefix)?);
                concat(parts)
            }
            StructuralObjectMember::Method {
                name,
                parameters,
                returns,
                presence,
            } => {
                let mut parts = vec![lower_method_name(name)];
                if *presence == StructuralObjectMemberPresence::Optional {
                    parts.push(literal("?"));
                }
                parts.push(lower_callable_signature(
                    lang,
                    parameters,
                    returns,
                    AttachedPrefix::Colon,
                )?);
                concat(parts)
            }
        };
        lowered_members.push(lowered);
    }
    Ok(typescript_layout::structural_object(
        lowered_members,
        SemicolonStyle::from_lang(lang),
    ))
}

pub(crate) fn lower(
    lang: &TypeScript,
    type_name: &TypeName,
) -> Result<CodeBlock, SigilStitchError> {
    lower_at(lang, type_name, Precedence::Function)
}
