#![deny(deprecated)]

use crate::code_block::CodeBlock;
use crate::error::SigilStitchError;
use crate::lang::scala_layout;
use crate::spec::where_spec::{CallableParam, CallableParamPresence, TypeArgument};
use crate::type_name::TypeName;
use crate::type_name_lowering::structure::{concat, literal, name, qualified, terminal};

fn associated_dot(base: CodeBlock, member: &str) -> CodeBlock {
    concat([base, literal("."), name(member)])
}

fn unsupported(reason: &str) -> SigilStitchError {
    super::unsupported_type_name("scala", reason)
}

fn integer_literal(value: &str) -> Result<CodeBlock, SigilStitchError> {
    let integer = value.parse::<i64>().map_err(|_| {
        unsupported("integer singleton value is outside Scala's Int and Long literal range")
    })?;
    // Intrinsic validation already checked canonical decimal spelling. The
    // native literal domain determines whether Scala needs a Long suffix.
    Ok(if i32::try_from(integer).is_ok() {
        literal(value)
    } else {
        literal(format!("{value}L"))
    })
}

fn union_member(type_name: &TypeName, indent_unit: &str) -> Result<CodeBlock, SigilStitchError> {
    if matches!(type_name, TypeName::Callable { .. }) {
        Ok(scala_layout::parenthesized_callable_type(
            lower_with_indent(type_name, indent_unit)?,
        ))
    } else {
        lower_with_indent(type_name, indent_unit)
    }
}

fn intersection_member(
    type_name: &TypeName,
    indent_unit: &str,
) -> Result<CodeBlock, SigilStitchError> {
    match type_name {
        TypeName::Union(_) => Ok(scala_layout::parenthesized_union_type(lower_with_indent(
            type_name,
            indent_unit,
        )?)),
        TypeName::Callable { .. } => Ok(scala_layout::parenthesized_callable_type(
            lower_with_indent(type_name, indent_unit)?,
        )),
        _ => lower_with_indent(type_name, indent_unit),
    }
}

#[cfg(test)]
fn lower(type_name: &TypeName) -> Result<CodeBlock, SigilStitchError> {
    lower_with_indent(type_name, "  ")
}

pub(crate) fn lower_with_indent(
    type_name: &TypeName,
    indent_unit: &str,
) -> Result<CodeBlock, SigilStitchError> {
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
        TypeName::Application { arguments, .. } if arguments.is_empty() => {
            return Err(unsupported("Scala type argument lists must not be empty"));
        }
        TypeName::Array(inner) => {
            scala_layout::type_wrapper("Array", vec![lower_with_indent(inner, indent_unit)?])
        }
        TypeName::ReadonlyArray(inner) => {
            scala_layout::type_wrapper("IArray", vec![lower_with_indent(inner, indent_unit)?])
        }
        TypeName::Application { base, arguments } => scala_layout::type_application(
            lower_with_indent(base, indent_unit)?,
            arguments
                .iter()
                .map(|argument| match argument {
                    TypeArgument::Single(value) => lower_with_indent(value, indent_unit),
                    TypeArgument::Expansion { .. } => Err(unsupported(
                        "Scala type applications do not express argument-pack expansion",
                    )),
                })
                .collect::<Result<_, _>>()?,
        ),
        TypeName::Callable {
            parameters,
            returns,
        } => {
            let params = parameters
                .iter()
                .map(|parameter| match parameter {
                    CallableParam::Single {
                        name: None,
                        type_name,
                        presence: CallableParamPresence::Required,
                    } => lower_with_indent(type_name, indent_unit),
                    CallableParam::Single { .. }
                    | CallableParam::Repeated { .. }
                    | CallableParam::Expansion { .. } => Err(unsupported(
                        "Scala function types cannot preserve this labelled, optional, repeated, or expanded parameter",
                    )),
                })
                .collect::<Result<Vec<_>, _>>()?;
            let return_block = match returns.as_slice() {
                [] => literal("Unit"),
                [return_type] => lower_with_indent(return_type, indent_unit)?,
                _ => {
                    return Err(unsupported(
                        "Scala supports at most one callable return slot",
                    ));
                }
            };
            scala_layout::callable_type(params, return_block, indent_unit)
        }
        TypeName::Union(members) => scala_layout::infix_type(
            members
                .iter()
                .map(|member| union_member(member, indent_unit))
                .collect::<Result<_, _>>()?,
            "|",
        ),
        TypeName::Intersection(members) => scala_layout::infix_type(
            members
                .iter()
                .map(|member| intersection_member(member, indent_unit))
                .collect::<Result<_, _>>()?,
            "&",
        ),
        TypeName::Pointer(_) => Err(unsupported("Scala has no pointer type expression"))?,
        TypeName::Slice(_) => Err(unsupported(
            "Scala has no slice type that preserves slice semantics",
        ))?,
        TypeName::Map { key, value } => scala_layout::type_wrapper(
            "Map",
            vec![
                lower_with_indent(key, indent_unit)?,
                lower_with_indent(value, indent_unit)?,
            ],
        ),
        TypeName::Optional(inner) => {
            scala_layout::type_wrapper("Option", vec![lower_with_indent(inner, indent_unit)?])
        }
        TypeName::Tuple(elements) if elements.is_empty() => literal("Unit"),
        TypeName::Tuple(elements) if elements.len() == 1 => scala_layout::type_wrapper(
            "Tuple1",
            vec![lower_with_indent(&elements[0], indent_unit)?],
        ),
        TypeName::Tuple(elements) => scala_layout::tuple_type(
            elements
                .iter()
                .map(|element| lower_with_indent(element, indent_unit))
                .collect::<Result<_, _>>()?,
        ),
        TypeName::Reference { .. } => Err(unsupported(
            "Scala has no reference modifier that preserves shared, mutable, and lifetime intent",
        ))?,
        TypeName::AssociatedType {
            base,
            qualifier: None,
            member,
        } => associated_dot(lower_with_indent(base, indent_unit)?, member),
        TypeName::AssociatedType {
            qualifier: Some(_), ..
        } => Err(unsupported(
            "Scala path-dependent types do not use a separate qualifier",
        ))?,
        TypeName::ImplTrait { .. } => Err(unsupported("Scala has no impl-trait type expression"))?,
        TypeName::DynTrait { .. } => {
            Err(unsupported("Scala has no dynamic-trait type expression"))?
        }
        TypeName::Wildcard {
            upper_bound,
            lower_bound,
        } => match (upper_bound, lower_bound) {
            (Some(bound), None) => {
                concat([literal("? <: "), lower_with_indent(bound, indent_unit)?])
            }
            (None, Some(bound)) => {
                concat([literal("? >: "), lower_with_indent(bound, indent_unit)?])
            }
            (None, None) => literal("?"),
            (Some(_), Some(_)) => unreachable!("intrinsic validation rejects dual bounds"),
        },
        TypeName::IntegerLiteral(value) => integer_literal(value)?,
        TypeName::StringLiteral(_) => {
            Err(unsupported("Scala has no string singleton type expression"))?
        }
        TypeName::StructuralObject(_) => Err(unsupported(
            "structural object types are not supported by this language adapter",
        ))?,
    })
}

#[cfg(test)]
assert_string_literal_rejection!("scala", "Scala has no string singleton type expression");
