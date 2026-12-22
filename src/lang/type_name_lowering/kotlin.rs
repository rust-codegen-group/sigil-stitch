#![deny(deprecated)]

use crate::code_block::CodeBlock;
use crate::error::SigilStitchError;
use crate::spec::where_spec::{CallableParam, CallableParamPresence, TypeArgument};
use crate::type_name::TypeName;
use crate::type_name_lowering::structure::{
    concat, delimited_soft, join, literal, name, qualified, surround, terminal,
};

fn generic_delimited(
    base: CodeBlock,
    params: Vec<CodeBlock>,
    open: &str,
    close: &str,
) -> CodeBlock {
    concat([base, delimited_soft(open, params, ",", close)])
}

fn generic_wrap(wrapper: &str, params: Vec<CodeBlock>, open: &str, close: &str) -> CodeBlock {
    concat([
        literal(wrapper),
        delimited_soft(
            if open.is_empty() && !wrapper.is_empty() {
                " "
            } else {
                open
            },
            params,
            ",",
            close,
        ),
    ])
}

fn prefix(prefix: &str, inner: CodeBlock) -> CodeBlock {
    concat([literal(prefix), inner])
}

fn postfix(inner: CodeBlock, suffix: &str) -> CodeBlock {
    concat([inner, literal(suffix)])
}

fn delimited(open: &str, items: Vec<CodeBlock>, separator: &str, close: &str) -> CodeBlock {
    surround(open, join(items, separator), close)
}

fn associated_dot(base: CodeBlock, member: &str) -> CodeBlock {
    concat([base, literal("."), name(member)])
}

fn wildcard(
    upper: Option<CodeBlock>,
    lower: Option<CodeBlock>,
    unbounded: &str,
    upper_keyword: &str,
    lower_keyword: &str,
) -> CodeBlock {
    match (upper, lower) {
        (Some(bound), None) => prefix(upper_keyword, bound),
        (None, Some(bound)) => prefix(lower_keyword, bound),
        (None, None) => literal(unbounded),
        (Some(_), Some(_)) => unreachable!("intrinsic validation rejects dual bounds"),
    }
}

fn unsupported(reason: &str) -> SigilStitchError {
    super::unsupported_type_name("kt", reason)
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
        TypeName::Array(inner) => generic_wrap("Array", vec![lower(inner)?], "<", ">"),
        TypeName::ReadonlyArray(inner) => generic_wrap("List", vec![lower(inner)?], "<", ">"),
        TypeName::Application { base, arguments } => generic_delimited(
            lower(base)?,
            lower_application_arguments(arguments)?,
            "<",
            ">",
        ),
        TypeName::Union(_) => Err(unsupported("Kotlin has no union type expression"))?,
        TypeName::Intersection(_) => Err(unsupported(
            "Kotlin has no general intersection type expression",
        ))?,
        TypeName::Pointer(_) => Err(unsupported("Kotlin has no pointer type expression"))?,
        TypeName::Slice(_) => Err(unsupported("Kotlin has no slice type expression"))?,
        TypeName::Map { key, value } => {
            generic_wrap("Map", vec![lower(key)?, lower(value)?], "<", ">")
        }
        TypeName::Optional(inner) if matches!(inner.as_ref(), TypeName::Callable { .. }) => {
            postfix(surround("(", lower(inner)?, ")"), "?")
        }
        TypeName::Optional(inner) => postfix(lower(inner)?, "?"),
        TypeName::Tuple(_) => Err(unsupported("Kotlin has no tuple type expression"))?,
        TypeName::Reference { .. } => Err(unsupported("Kotlin has no reference type modifier"))?,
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
            "Kotlin nested types do not use a trait qualifier",
        ))?,
        TypeName::ImplTrait { .. } => Err(unsupported("Kotlin has no impl-trait type expression"))?,
        TypeName::DynTrait { .. } => {
            Err(unsupported("Kotlin has no dynamic-trait type expression"))?
        }
        TypeName::Wildcard {
            upper_bound,
            lower_bound,
        } => wildcard(
            upper_bound.as_deref().map(lower).transpose()?,
            lower_bound.as_deref().map(lower).transpose()?,
            "*",
            "out ",
            "in ",
        ),
        TypeName::IntegerLiteral(_) => Err(unsupported(
            "integer singleton types are not supported by this language adapter",
        ))?,
        TypeName::StringLiteral(_) => Err(unsupported(
            "Kotlin has no string singleton type expression",
        ))?,
        TypeName::StructuralObject(_) => Err(unsupported(
            "structural object types are not supported by this language adapter",
        ))?,
    })
}

#[cfg(test)]
assert_string_literal_rejection!("kt", "Kotlin has no string singleton type expression");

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
        [] => Ok(literal("Unit")),
        [return_type] => lower(return_type),
        _ => Err(unsupported(
            "this language supports at most one callable return slot",
        )),
    }
}
