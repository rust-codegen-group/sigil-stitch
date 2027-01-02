#![deny(deprecated)]

use crate::code_block::CodeBlock;
use crate::error::SigilStitchError;
use crate::lang::ocaml_layout;
use crate::spec::where_spec::{CallableParam, CallableParamPresence, TypeArgument};
use crate::type_name::TypeName;
use crate::type_name_lowering::structure::{literal, qualified, surround, terminal};

fn parenthesized_compound_type(type_name: &TypeName) -> Result<CodeBlock, SigilStitchError> {
    let lowered = lower(type_name)?;
    if ocaml_layout::needs_compound_parens(type_name) {
        Ok(surround("(", lowered, ")"))
    } else {
        Ok(lowered)
    }
}

fn unsupported(reason: &str) -> SigilStitchError {
    super::unsupported_type_name("ml", reason)
}

fn postfix_type(type_name: &TypeName, suffix: &str) -> Result<CodeBlock, SigilStitchError> {
    let inner = parenthesized_compound_type(type_name)?;
    Ok(ocaml_layout::single_type_application(
        inner,
        literal(suffix),
    ))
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
        TypeName::Array(inner) => postfix_type(inner, "array")?,
        TypeName::ReadonlyArray(inner) => postfix_type(inner, "list")?,
        TypeName::Application { base, arguments } => lower_application(lower(base)?, arguments)?,
        TypeName::Union(_) => Err(unsupported("OCaml has no union type expression"))?,
        TypeName::Intersection(_) => Err(unsupported("OCaml has no intersection type expression"))?,
        TypeName::Pointer(_) => Err(unsupported(
            "OCaml pointer lowering requires an explicit pointer constructor",
        ))?,
        TypeName::Slice(_) => Err(unsupported("OCaml has no slice type expression"))?,
        TypeName::Map { key, value } => ocaml_layout::multi_type_application(
            vec![lower(key)?, lower(value)?],
            literal("Hashtbl.t"),
        ),
        TypeName::Optional(inner) => postfix_type(inner, "option")?,
        TypeName::Tuple(elements) if elements.is_empty() => literal("unit"),
        TypeName::Tuple(elements) if elements.len() == 1 => {
            Err(unsupported("OCaml has no single-element tuple syntax"))?
        }
        TypeName::Tuple(elements) => {
            let lowered_elements: Vec<CodeBlock> = elements
                .iter()
                .map(parenthesized_compound_type)
                .collect::<Result<_, _>>()?;
            ocaml_layout::tuple_type(lowered_elements)
        }
        TypeName::Reference {
            inner,
            mutable: true,
            lifetime: None,
        } => postfix_type(inner, "ref")?,
        TypeName::Reference {
            lifetime: Some(_), ..
        } => Err(unsupported("OCaml references cannot carry lifetimes"))?,
        TypeName::Reference { .. } => Err(unsupported(
            "OCaml has no immutable reference type modifier",
        ))?,
        TypeName::Callable {
            parameters,
            returns,
        } => {
            let mut items = lower_callable_parameters(parameters)?;
            items.push(lower_callable_returns(returns)?);
            ocaml_layout::callable_type(items)
        }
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

fn lower_application(
    base: CodeBlock,
    arguments: &[TypeArgument],
) -> Result<CodeBlock, SigilStitchError> {
    match arguments {
        [] => Err(unsupported("this target has no empty type-argument syntax")),
        [TypeArgument::Single(value)] => Ok(ocaml_layout::single_type_application(
            parenthesized_compound_type(value)?,
            base,
        )),
        many => {
            let lowered: Vec<CodeBlock> = many
                .iter()
                .map(|argument| match argument {
                    TypeArgument::Single(value) => lower(value),
                    TypeArgument::Expansion { .. } => Err(unsupported(
                        "argument-pack expansion is not supported in this type application",
                    )),
                })
                .collect::<Result<_, _>>()?;
            Ok(ocaml_layout::multi_type_application(lowered, base))
        }
    }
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
