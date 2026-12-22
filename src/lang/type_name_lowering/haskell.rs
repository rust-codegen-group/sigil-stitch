#![deny(deprecated)]

use crate::code_block::CodeBlock;
use crate::error::SigilStitchError;
use crate::spec::where_spec::{CallableParam, CallableParamPresence, TypeArgument};
use crate::type_name::{TypeName, is_compound_type};
use crate::type_name_lowering::structure::{concat, join, literal, qualified, surround, terminal};

fn is_compound(type_name: &TypeName) -> bool {
    matches!(type_name, TypeName::Map { .. }) || is_compound_type(type_name)
}

fn symbolic_name(name: &str, block: CodeBlock) -> CodeBlock {
    if crate::lang::haskell::is_symbolic_name(name) {
        surround("(", block, ")")
    } else {
        block
    }
}

fn generic_prefix(base: CodeBlock, params: Vec<(CodeBlock, bool)>) -> CodeBlock {
    let mut parts = vec![base];
    for (parameter, is_compound) in params {
        parts.push(literal(" "));
        parts.push(if is_compound {
            surround("(", parameter, ")")
        } else {
            parameter
        });
    }
    concat(parts)
}

fn application_base(base: &TypeName) -> Result<CodeBlock, SigilStitchError> {
    let lowered = lower(base)?;
    if is_compound(base) {
        Ok(surround("(", lowered, ")"))
    } else {
        Ok(lowered)
    }
}

fn delimited(open: &str, items: Vec<CodeBlock>, separator: &str, close: &str) -> CodeBlock {
    surround(open, join(items, separator), close)
}

fn curried(mut params: Vec<CodeBlock>, return_type: CodeBlock, arrow: &str) -> CodeBlock {
    params.push(return_type);
    join(params, arrow)
}

fn unsupported(reason: &str) -> SigilStitchError {
    super::unsupported_type_name("hs", reason)
}

fn data_map() -> CodeBlock {
    terminal(&TypeName::importable("Data.Map", "Map"))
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
        } => symbolic_name(name, qualified(module, ".", name)),
        TypeName::Importable { name, .. } | TypeName::Primitive(name) | TypeName::Raw(name) => {
            symbolic_name(name, terminal(type_name))
        }
        TypeName::Array(inner) | TypeName::ReadonlyArray(inner) => {
            delimited("[", vec![lower(inner)?], "", "]")
        }
        TypeName::Application { base, arguments } => {
            let mut params = Vec::with_capacity(arguments.len());
            for argument in arguments {
                match argument {
                    TypeArgument::Single(value) => {
                        params.push((lower(value)?, is_compound(value)));
                    }
                    TypeArgument::Expansion { .. } => {
                        return Err(unsupported(
                            "Haskell does not support C++-style type argument expansion",
                        ));
                    }
                }
            }
            generic_prefix(application_base(base)?, params)
        }
        TypeName::Parameter(name) => literal(name.clone()),
        TypeName::Union(_) => Err(unsupported("Haskell has no union type expression"))?,
        TypeName::Intersection(_) => {
            Err(unsupported("Haskell has no intersection type expression"))?
        }
        TypeName::Pointer(_) => Err(unsupported(
            "Haskell pointer lowering requires an explicit pointer constructor",
        ))?,
        TypeName::Slice(_) => Err(unsupported("Haskell has no slice type expression"))?,
        TypeName::Map { key, value } => generic_prefix(
            data_map(),
            [key.as_ref(), value.as_ref()]
                .into_iter()
                .map(|parameter| Ok((lower(parameter)?, is_compound(parameter))))
                .collect::<Result<_, SigilStitchError>>()?,
        ),
        TypeName::Optional(inner) => {
            generic_prefix(literal("Maybe"), vec![(lower(inner)?, is_compound(inner))])
        }
        TypeName::Tuple(elements) if elements.len() == 1 => {
            Err(unsupported("Haskell has no single-element tuple syntax"))?
        }
        TypeName::Tuple(elements) => delimited(
            "(",
            elements.iter().map(lower).collect::<Result<_, _>>()?,
            ", ",
            ")",
        ),
        TypeName::Reference { .. } => Err(unsupported("Haskell has no reference type expression"))?,
        TypeName::Callable {
            parameters,
            returns,
        } => {
            let mut lowered = Vec::with_capacity(parameters.len());
            for parameter in parameters {
                match parameter {
                    CallableParam::Single { name: Some(_), .. }
                    | CallableParam::Single {
                        presence: CallableParamPresence::Optional,
                        ..
                    }
                    | CallableParam::Repeated { .. }
                    | CallableParam::Expansion { .. } => {
                        return Err(unsupported(
                            "Haskell callable types cannot preserve labelled or variadic segments",
                        ));
                    }
                    CallableParam::Single {
                        name: None,
                        type_name,
                        ..
                    } => lowered.push(function_parameter(type_name)?),
                }
            }
            if lowered.is_empty() {
                return Err(unsupported("Haskell has no nullary callable type"));
            }
            let return_type = match returns.as_slice() {
                [] => literal("()"),
                [return_type] => lower(return_type)?,
                _ => {
                    return Err(unsupported(
                        "Haskell supports at most one callable return slot",
                    ));
                }
            };
            curried(lowered, return_type, " -> ")
        }
        TypeName::AssociatedType { .. } => Err(unsupported(
            "Haskell has no associated-type projection expression",
        ))?,
        TypeName::ImplTrait { .. } => {
            Err(unsupported("Haskell has no impl-trait type expression"))?
        }
        TypeName::DynTrait { .. } => {
            Err(unsupported("Haskell has no dynamic-trait type expression"))?
        }
        TypeName::Wildcard { .. } => Err(unsupported("Haskell has no wildcard type expression"))?,
        TypeName::IntegerLiteral(_) => Err(unsupported(
            "integer singleton types are not supported by this language adapter",
        ))?,
        TypeName::StringLiteral(_) => Err(unsupported(
            "Haskell has no string singleton type expression",
        ))?,
        TypeName::StructuralObject(_) => Err(unsupported(
            "structural object types are not supported by this language adapter",
        ))?,
    })
}

#[cfg(test)]
assert_string_literal_rejection!("hs", "Haskell has no string singleton type expression");
