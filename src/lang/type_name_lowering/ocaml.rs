#![deny(deprecated)]

use crate::code_block::CodeBlock;
use crate::error::SigilStitchError;
use crate::spec::where_spec::{CallableParam, CallableParamPresence, TypeArgument};
use crate::type_name::TypeName;
use crate::type_name_lowering::structure::{
    concat, delimited_soft, join, join_soft, literal, qualified, surround, terminal,
};

fn application_parameter(type_name: &TypeName) -> Result<CodeBlock, SigilStitchError> {
    let lowered = lower(type_name)?;
    if matches!(type_name, TypeName::Tuple(_) | TypeName::Callable { .. }) {
        Ok(surround("(", lowered, ")"))
    } else {
        Ok(lowered)
    }
}

fn generic_postfix(base: CodeBlock, params: Vec<CodeBlock>) -> CodeBlock {
    if params.len() == 1 {
        concat([params.into_iter().next().unwrap(), literal(" "), base])
    } else {
        concat([delimited_soft("(", params, ",", ")"), literal(" "), base])
    }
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

fn curried(mut params: Vec<CodeBlock>, return_type: CodeBlock, arrow: &str) -> CodeBlock {
    params.push(return_type);
    join(params, arrow)
}

fn unsupported(reason: &str) -> SigilStitchError {
    super::unsupported_type_name("ml", reason)
}

fn postfix_type(type_name: &TypeName, suffix: &str) -> Result<CodeBlock, SigilStitchError> {
    let inner = application_parameter(type_name)?;
    Ok(postfix(inner, suffix))
}

fn function_parameter(type_name: &TypeName) -> Result<CodeBlock, SigilStitchError> {
    let lowered = lower(type_name)?;
    if matches!(type_name, TypeName::Callable { .. }) {
        Ok(surround("(", lowered, ")"))
    } else {
        Ok(lowered)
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
        TypeName::Array(inner) => postfix_type(inner, " array")?,
        TypeName::ReadonlyArray(inner) => postfix_type(inner, " list")?,
        TypeName::Application { base, arguments } => {
            generic_postfix(lower(base)?, lower_application_arguments(arguments)?)
        }
        TypeName::Union(_) => Err(unsupported("OCaml has no union type expression"))?,
        TypeName::Intersection(_) => Err(unsupported("OCaml has no intersection type expression"))?,
        TypeName::Pointer(_) => Err(unsupported(
            "OCaml pointer lowering requires an explicit pointer constructor",
        ))?,
        TypeName::Slice(_) => Err(unsupported("OCaml has no slice type expression"))?,
        TypeName::Map { key, value } => {
            delimited("(", vec![lower(key)?, lower(value)?], ", ", ") Hashtbl.t")
        }
        TypeName::Optional(inner) => postfix_type(inner, " option")?,
        TypeName::Tuple(elements) if elements.is_empty() => literal("unit"),
        TypeName::Tuple(elements) if elements.len() == 1 => {
            Err(unsupported("OCaml has no single-element tuple syntax"))?
        }
        TypeName::Tuple(elements) => {
            infix(elements.iter().map(lower).collect::<Result<_, _>>()?, " * ")
        }
        TypeName::Reference {
            inner,
            mutable: true,
            lifetime: None,
        } => postfix_type(inner, " ref")?,
        TypeName::Reference {
            lifetime: Some(_), ..
        } => Err(unsupported("OCaml references cannot carry lifetimes"))?,
        TypeName::Reference { .. } => Err(unsupported(
            "OCaml has no immutable reference type modifier",
        ))?,
        TypeName::Callable {
            parameters,
            returns,
        } => curried(
            lower_callable_parameters(parameters)?,
            lower_callable_returns(returns)?,
            " -> ",
        ),
        TypeName::AssociatedType { .. } => Err(unsupported(
            "OCaml has no associated-type projection expression",
        ))?,
        TypeName::ImplTrait { .. } => Err(unsupported("OCaml has no impl-trait type expression"))?,
        TypeName::DynTrait { .. } => {
            Err(unsupported("OCaml has no dynamic-trait type expression"))?
        }
        TypeName::Wildcard { .. } => Err(unsupported("OCaml has no wildcard type expression"))?,
        TypeName::IntegerLiteral(_) => Err(unsupported(
            "integer singleton types are not supported by this language adapter",
        ))?,
        TypeName::StringLiteral(_) => {
            Err(unsupported("OCaml has no string singleton type expression"))?
        }
        TypeName::StructuralObject(_) => Err(unsupported(
            "structural object types are not supported by this language adapter",
        ))?,
    })
}

#[cfg(test)]
assert_string_literal_rejection!("ml", "OCaml has no string singleton type expression");

fn lower_application_arguments(
    arguments: &[TypeArgument],
) -> Result<Vec<CodeBlock>, SigilStitchError> {
    if arguments.is_empty() {
        return Err(unsupported("this target has no empty type-argument syntax"));
    }
    arguments
        .iter()
        .map(|argument| match argument {
            TypeArgument::Single(value) => application_parameter(value),
            TypeArgument::Expansion { .. } => Err(unsupported(
                "argument-pack expansion is not supported in this type application",
            )),
        })
        .collect()
}

fn lower_callable_parameters(
    parameters: &[CallableParam],
) -> Result<Vec<CodeBlock>, SigilStitchError> {
    if parameters.is_empty() {
        return Err(unsupported(
            "OCaml has no nullary function type distinct from its result type",
        ));
    }
    parameters
        .iter()
        .map(|parameter| match parameter {
            CallableParam::Single {
                name: None,
                type_name,
                presence: CallableParamPresence::Required,
            } => function_parameter(type_name),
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
        [] => Ok(literal("unit")),
        [return_type] => lower(return_type),
        _ => Err(unsupported(
            "this language supports at most one callable return slot",
        )),
    }
}
