#![deny(deprecated)]

use crate::code_block::CodeBlock;
use crate::error::SigilStitchError;
use crate::spec::where_spec::{CallableParam, CallableParamPresence, TypeArgument};
use crate::type_name::TypeName;
use crate::type_name_lowering::structure::{
    concat, delimited_soft, join, join_soft, literal, name, qualified, surround, terminal,
};

fn generic_delimited(
    base: CodeBlock,
    params: Vec<CodeBlock>,
    open: &str,
    close: &str,
) -> CodeBlock {
    concat([base, delimited_soft(open, params, ",", close)])
}

fn postfix(inner: CodeBlock, suffix: &str) -> CodeBlock {
    concat([inner, literal(suffix)])
}

fn delimited(open: &str, items: Vec<CodeBlock>, separator: &str, close: &str) -> CodeBlock {
    surround(open, join(items, separator), close)
}

fn infix(items: Vec<CodeBlock>, separator: &str) -> CodeBlock {
    join_soft(items, separator.trim_start())
}

fn associated_dot(base: CodeBlock, member: &str) -> CodeBlock {
    concat([base, literal("."), name(member)])
}

fn bounds(keyword: &str, values: Vec<CodeBlock>) -> CodeBlock {
    concat([literal(keyword), join(values, " & ")])
}

fn unsupported(reason: &str) -> SigilStitchError {
    super::unsupported_type_name("swift", reason)
}

fn parenthesized(type_name: &TypeName) -> Result<CodeBlock, SigilStitchError> {
    Ok(surround("(", lower(type_name)?, ")"))
}

fn optional_inner(type_name: &TypeName) -> Result<CodeBlock, SigilStitchError> {
    if matches!(
        type_name,
        TypeName::Intersection(_) | TypeName::Callable { .. }
    ) {
        parenthesized(type_name)
    } else {
        lower(type_name)
    }
}

fn intersection_member(type_name: &TypeName) -> Result<CodeBlock, SigilStitchError> {
    if matches!(type_name, TypeName::Callable { .. }) {
        parenthesized(type_name)
    } else {
        lower(type_name)
    }
}

pub(crate) fn lower(type_name: &TypeName) -> Result<CodeBlock, SigilStitchError> {
    Ok(match type_name {
        TypeName::Importable {
            module,
            name,
            qualified: true,
            ..
        } => qualified(module, ".", name),
        TypeName::Importable { .. } | TypeName::Primitive(_) | TypeName::Raw(_) => {
            terminal(type_name)
        }
        TypeName::Parameter(value) => literal(value.clone()),
        TypeName::Array(inner) => delimited("[", vec![lower(inner)?], "", "]"),
        TypeName::ReadonlyArray(_) => Err(unsupported(
            "Swift has no readonly-array type distinct from Array",
        ))?,
        TypeName::Application { base, arguments } => generic_delimited(
            lower(base)?,
            lower_application_arguments(arguments)?,
            "<",
            ">",
        ),
        TypeName::Union(_) => Err(unsupported("Swift has no union type expression"))?,
        TypeName::Intersection(members) => infix(
            members
                .iter()
                .map(intersection_member)
                .collect::<Result<_, _>>()?,
            " & ",
        ),
        TypeName::Pointer(_) => Err(unsupported(
            "Swift pointer types require a selected pointer ownership and mutability",
        ))?,
        TypeName::Slice(_) => Err(unsupported(
            "Swift has no slice type that preserves slice semantics",
        ))?,
        TypeName::Map { key, value } => delimited("[", vec![lower(key)?, lower(value)?], ": ", "]"),
        TypeName::Optional(inner) => postfix(optional_inner(inner)?, "?"),
        TypeName::Tuple(elements) if elements.len() == 1 => {
            Err(unsupported("Swift has no single-element tuple type"))?
        }
        TypeName::Tuple(elements) => delimited(
            "(",
            elements.iter().map(lower).collect::<Result<_, _>>()?,
            ", ",
            ")",
        ),
        TypeName::Reference { .. } => Err(unsupported(
            "Swift has no reference modifier that preserves shared, mutable, and lifetime intent",
        ))?,
        TypeName::Callable {
            parameters,
            returns,
        } => concat([
            delimited("(", lower_callable_parameters(parameters)?, ", ", ")"),
            literal(" -> "),
            lower_callable_returns(returns)?,
        ]),
        TypeName::AssociatedType {
            base,
            qualifier: None,
            member,
        } => associated_dot(lower(base)?, member),
        TypeName::AssociatedType {
            qualifier: Some(_), ..
        } => Err(unsupported(
            "Swift member types do not use a separate qualifier",
        ))?,
        TypeName::ImplTrait { bounds: values } => {
            bounds("some ", values.iter().map(lower).collect::<Result<_, _>>()?)
        }
        TypeName::DynTrait { bounds: values } => {
            bounds("any ", values.iter().map(lower).collect::<Result<_, _>>()?)
        }
        TypeName::Wildcard { .. } => Err(unsupported("Swift has no wildcard type expression"))?,
        TypeName::IntegerLiteral(_) => Err(unsupported(
            "integer singleton types are not supported by this language adapter",
        ))?,
        TypeName::StringLiteral(_) => {
            Err(unsupported("Swift has no string singleton type expression"))?
        }
        TypeName::StructuralObject(_) => Err(unsupported(
            "structural object types are not supported by this language adapter",
        ))?,
    })
}

#[cfg(test)]
assert_string_literal_rejection!("swift", "Swift has no string singleton type expression");

fn lower_application_arguments(
    arguments: &[TypeArgument],
) -> Result<Vec<CodeBlock>, SigilStitchError> {
    if arguments.is_empty() {
        return Err(unsupported("this target has no empty type-argument syntax"));
    }
    arguments
        .iter()
        .map(|argument| match argument {
            TypeArgument::Single(value) => lower(value),
            TypeArgument::Expansion { .. } => Err(unsupported(
                "argument-pack expansion is not supported in this type application",
            )),
        })
        .collect()
}

fn lower_callable_parameters(
    parameters: &[CallableParam],
) -> Result<Vec<CodeBlock>, SigilStitchError> {
    parameters
        .iter()
        .map(|parameter| match parameter {
            CallableParam::Single {
                name: None,
                type_name,
                presence: CallableParamPresence::Required,
            } => lower(type_name),
            CallableParam::Single { .. }
            | CallableParam::Repeated { .. }
            | CallableParam::Expansion { .. } => Err(unsupported(
                "this callable type cannot preserve labelled, optional, repeated, or expanded slots",
            )),
        })
        .collect()
}

fn lower_callable_returns(returns: &[TypeName]) -> Result<CodeBlock, SigilStitchError> {
    match returns {
        [] => Ok(literal("Void")),
        [return_type] => lower(return_type),
        _ => Err(unsupported(
            "this language supports at most one callable return slot",
        )),
    }
}
