#![deny(deprecated)]

use crate::code_block::CodeBlock;
use crate::error::SigilStitchError;
use crate::spec::where_spec::{CallableParam, CallableParamPresence, TypeArgument};
use crate::type_name::TypeName;
use crate::type_name_lowering::structure::{
    concat, delimited_soft, join, literal, qualified, surround, terminal,
};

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

fn delimited(open: &str, items: Vec<CodeBlock>, separator: &str, close: &str) -> CodeBlock {
    surround(open, join(items, separator), close)
}

fn unsupported(reason: &str) -> SigilStitchError {
    super::unsupported_type_name("go", reason)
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
        TypeName::Array(inner) => prefix("[]", lower(inner)?),
        TypeName::ReadonlyArray(_) => Err(unsupported("Go has no readonly slice type expression"))?,
        TypeName::Application { base, arguments } => generic_delimited(
            lower(base)?,
            lower_application_arguments(arguments)?,
            "[",
            "]",
        ),
        TypeName::Union(_) => Err(unsupported(
            "Go unions are constraint terms, not standalone type expressions",
        ))?,
        TypeName::Intersection(_) => Err(unsupported(
            "Go intersections require a complete interface constraint",
        ))?,
        TypeName::Pointer(inner) | TypeName::Optional(inner) => prefix("*", lower(inner)?),
        TypeName::Slice(inner) => prefix("[]", lower(inner)?),
        TypeName::Map { key, value } => {
            delimited("map[", vec![lower(key)?, lower(value)?], "]", "")
        }
        TypeName::Tuple(_) => Err(unsupported(
            "Go tuples are result-list syntax, not type expressions",
        ))?,
        TypeName::Reference { .. } => Err(unsupported(
            "Go pointers do not preserve reference mutability semantics",
        ))?,
        TypeName::Callable {
            parameters,
            returns,
        } => concat([
            literal("func"),
            delimited("(", lower_callable_parameters(parameters)?, ", ", ")"),
            lower_callable_returns(returns)?,
        ]),
        TypeName::AssociatedType { .. } => {
            Err(unsupported("Go has no associated-type expression"))?
        }
        TypeName::ImplTrait { .. } => Err(unsupported("Go has no impl-trait type expression"))?,
        TypeName::DynTrait { .. } => Err(unsupported("Go has no dynamic-trait type expression"))?,
        TypeName::Wildcard {
            upper_bound: None,
            lower_bound: None,
        } => literal("any"),
        TypeName::Wildcard { .. } => {
            Err(unsupported("Go has no bounded wildcard type expression"))?
        }
        TypeName::IntegerLiteral(_) => Err(unsupported(
            "integer singleton types are not supported by this language adapter",
        ))?,
        TypeName::StringLiteral(_) => {
            Err(unsupported("Go has no string singleton type expression"))?
        }
        TypeName::StructuralObject(_) => Err(unsupported(
            "structural object types are not supported by this language adapter",
        ))?,
    })
}

#[cfg(test)]
assert_string_literal_rejection!("go", "Go has no string singleton type expression");

fn lower_callable_returns(returns: &[TypeName]) -> Result<CodeBlock, SigilStitchError> {
    match returns {
        [] => Ok(literal("")),
        [return_type] => Ok(concat([literal(" "), lower(return_type)?])),
        returns => Ok(concat([
            literal(" "),
            delimited_soft(
                "(",
                returns.iter().map(lower).collect::<Result<_, _>>()?,
                ",",
                ")",
            ),
        ])),
    }
}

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
