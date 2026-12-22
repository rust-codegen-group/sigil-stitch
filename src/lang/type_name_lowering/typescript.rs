#![deny(deprecated)]

use crate::code_block::CodeBlock;
use crate::code_node::{CodeNode, LayoutBlock, LayoutBreakMode, TrailingCommaPolicy};
use crate::error::SigilStitchError;
use crate::lang::type_lowering::typescript::is_identifier;
use crate::spec::where_spec::{CallableParam, CallableParamPresence, TypeArgument};
use crate::type_name::{StructuralObjectMember, StructuralObjectMemberPresence, TypeName};
use crate::type_name_lowering::structure::{
    block, concat, delimited_soft, join_soft, literal, name, qualified, string_literal, surround,
    terminal,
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

fn generic_delimited(
    base: CodeBlock,
    params: Vec<CodeBlock>,
    open: &str,
    close: &str,
) -> CodeBlock {
    concat([base, delimited_soft(open, params, ",", close)])
}

fn prefix(prefix: &str, inner: CodeBlock) -> CodeBlock {
    concat([literal(prefix), inner])
}

fn postfix(inner: CodeBlock, suffix: &str) -> CodeBlock {
    concat([inner, literal(suffix)])
}

fn infix(items: Vec<CodeBlock>, separator: &str) -> CodeBlock {
    join_soft(items, separator.trim_start())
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

fn lower_at(
    type_name: &TypeName,
    minimum_precedence: Precedence,
) -> Result<CodeBlock, SigilStitchError> {
    let block = lower_unparenthesized(type_name)?;
    if precedence(type_name) < minimum_precedence {
        Ok(surround("(", block, ")"))
    } else {
        Ok(block)
    }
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

fn lower_unparenthesized(type_name: &TypeName) -> Result<CodeBlock, SigilStitchError> {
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
        TypeName::Array(inner) => postfix(lower_at(inner, Precedence::Postfix)?, "[]"),
        TypeName::ReadonlyArray(inner) => prefix(
            "readonly ",
            postfix(lower_at(inner, Precedence::Postfix)?, "[]"),
        ),
        TypeName::Application { base, arguments } if supports_generic_application(base) => {
            let mut rendered = Vec::with_capacity(arguments.len());
            for argument in arguments {
                rendered.push(match argument {
                    TypeArgument::Single(value) => lower_at(value, Precedence::Function)?,
                    TypeArgument::Expansion { .. } => {
                        return Err(unsupported(
                            "TypeScript has no expansion syntax in a generic argument list",
                        ));
                    }
                });
            }
            generic_delimited(lower_at(base, Precedence::Postfix)?, rendered, "<", ">")
        }
        TypeName::Application { .. } => {
            Err(unsupported("TypeScript application requires a named base"))?
        }
        TypeName::Parameter(name) => literal(name.clone()),
        TypeName::Union(members) => infix(
            members
                .iter()
                .map(|member| lower_at(member, Precedence::Union))
                .collect::<Result<_, _>>()?,
            " | ",
        ),
        TypeName::Intersection(members) => infix(
            members
                .iter()
                .map(|member| lower_at(member, Precedence::Intersection))
                .collect::<Result<_, _>>()?,
            " & ",
        ),
        TypeName::Pointer(_) => Err(unsupported("TypeScript has no pointer type expression"))?,
        TypeName::Slice(_) => Err(unsupported(
            "TypeScript has no slice type distinct from an array",
        ))?,
        TypeName::Map { key, value } => concat([
            literal("Record"),
            delimited_soft(
                "<",
                vec![
                    lower_at(key, Precedence::Function)?,
                    lower_at(value, Precedence::Function)?,
                ],
                ",",
                ">",
            ),
        ]),
        TypeName::Optional(inner) => infix(
            vec![lower_at(inner, Precedence::Union)?, literal("null")],
            " | ",
        ),
        TypeName::Tuple(elements) => delimited_soft(
            "[",
            elements
                .iter()
                .map(|element| lower_at(element, Precedence::Function))
                .collect::<Result<_, _>>()?,
            ",",
            "]",
        ),
        TypeName::Reference { .. } => {
            Err(unsupported("TypeScript has no reference type modifier"))?
        }
        TypeName::Callable {
            parameters,
            returns,
        } => concat([
            lower_callable_parameters(parameters)?,
            literal(" => "),
            lower_callable_return(returns)?,
        ]),
        TypeName::StructuralObject(members) => lower_structural_object(members)?,
        TypeName::AssociatedType {
            base,
            qualifier: None,
            member,
        } => associated_index(lower_at(base, Precedence::Postfix)?, member),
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

fn lower_callable_return(returns: &[TypeName]) -> Result<CodeBlock, SigilStitchError> {
    match returns {
        [] => Ok(literal("void")),
        [return_type] => lower_at(return_type, Precedence::Function),
        _ => Err(unsupported(
            "TypeScript supports at most one callable return slot",
        )),
    }
}

fn lower_callable_parameters(parameters: &[CallableParam]) -> Result<CodeBlock, SigilStitchError> {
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
                    let optional = matches!(presence, CallableParamPresence::Optional);
                    Ok(concat([
                        name(label),
                        literal(if optional { "?: " } else { ": " }),
                        lower_at(type_name, Precedence::Function)?,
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
                        lower_at(element_type, Precedence::Postfix)?,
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
                        literal(": "),
                        lower_at(pattern, Precedence::Function)?,
                    ]))
                }
            }
        })
        .collect::<Result<Vec<_>, SigilStitchError>>()?;
    Ok(delimited_soft("(", params, ",", ")"))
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
    members: &[StructuralObjectMember],
) -> Result<CodeBlock, SigilStitchError> {
    if members.is_empty() {
        return Ok(literal("{}"));
    }
    let mut seen_names = std::collections::HashSet::new();
    let mut nodes = Vec::new();
    for (index, member) in members.iter().enumerate() {
        let member_name = match member {
            StructuralObjectMember::Property { name, .. }
            | StructuralObjectMember::Method { name, .. } => name.as_str(),
        };
        if !seen_names.insert(member_name) {
            return Err(unsupported(
                "TypeScript structural object members must have distinct names",
            ));
        }
        if index > 0 {
            nodes.push(CodeNode::Literal(";".to_owned()));
            nodes.push(CodeNode::SoftBreak);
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
                parts.push(literal(match presence {
                    StructuralObjectMemberPresence::Optional => "?: ",
                    StructuralObjectMemberPresence::Required => ": ",
                }));
                parts.push(lower_at(type_name, Precedence::Function)?);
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
                parts.push(lower_callable_parameters(parameters)?);
                parts.push(literal(": "));
                parts.push(lower_callable_return(returns)?);
                concat(parts)
            }
        };
        nodes.extend(lowered.nodes);
    }
    let layout = LayoutBlock::consistent(LayoutBreakMode::Space, "{ ", " }", "{", "}", nodes)
        .with_coupled_edges()
        .with_trailing_separator(TrailingCommaPolicy::IfBroken, ";");
    Ok(block(vec![CodeNode::Layout(layout)]))
}

pub(crate) fn lower(type_name: &TypeName) -> Result<CodeBlock, SigilStitchError> {
    lower_at(type_name, Precedence::Function)
}
