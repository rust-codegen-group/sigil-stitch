#![deny(deprecated)]

use crate::code_block::CodeBlock;
use crate::error::SigilStitchError;
use crate::lang::rust_layout::{self, TypeArgumentStyle};
use crate::spec::where_spec::{CallableParam, CallableParamPresence, TypeArgument};
use crate::type_name::TypeName;
use crate::type_name_lowering::structure::{concat, literal, name, qualified, surround, terminal};

fn prefix(prefix: &str, inner: CodeBlock) -> CodeBlock {
    concat([literal(prefix), inner])
}

fn reference_with_lifetime(inner: CodeBlock, mutable: bool, lifetime: &str) -> CodeBlock {
    prefix(
        &format!("&{lifetime} {}", if mutable { "mut " } else { "" }),
        inner,
    )
}

fn associated_qualified(base: CodeBlock, qualifier: Option<CodeBlock>, member: &str) -> CodeBlock {
    match qualifier {
        Some(qualifier) => concat([
            literal("<"),
            base,
            literal(" as "),
            qualifier,
            literal(">::"),
            name(member),
        ]),
        None => concat([base, literal("::"), name(member)]),
    }
}

fn unsupported(reason: &str) -> SigilStitchError {
    super::unsupported_type_name("rs", reason)
}

fn std_collections(name: &str) -> CodeBlock {
    terminal(&TypeName::importable("std::collections", name))
}

pub(crate) fn lower(type_name: &TypeName) -> Result<CodeBlock, SigilStitchError> {
    Ok(match type_name {
        TypeName::Importable {
            module,
            name,
            qualified: true,
            ..
        } => qualified(module, "::", name),
        TypeName::Importable { .. } | TypeName::Primitive(_) | TypeName::Raw(_) => {
            terminal(type_name)
        }
        TypeName::Parameter(value) => literal(value.clone()),
        TypeName::Array(inner) => concat([
            literal("Vec"),
            rust_layout::type_arguments(
                vec![lower(inner)?],
                rust_layout::single_type_argument_style(inner),
            ),
        ]),
        TypeName::ReadonlyArray(_) => {
            Err(unsupported("Rust has no readonly vector type expression"))?
        }
        TypeName::Application { base, arguments } => {
            let style = match arguments.as_slice() {
                [TypeArgument::Single(single)] => rust_layout::single_type_argument_style(single),
                _ => TypeArgumentStyle::Delimited,
            };
            concat([
                lower(base)?,
                rust_layout::type_arguments(lower_application_arguments(arguments)?, style),
            ])
        }
        TypeName::Union(_) => Err(unsupported("Rust has no union type expression"))?,
        TypeName::Intersection(_) => Err(unsupported(
            "Rust trait bounds are not standalone intersection types",
        ))?,
        TypeName::Pointer(inner) => prefix("*const ", lower(inner)?),
        TypeName::Slice(inner) => surround("&[", lower(inner)?, "]"),
        TypeName::Map { key, value } => concat([
            std_collections("HashMap"),
            rust_layout::type_arguments(
                vec![lower(key)?, lower(value)?],
                TypeArgumentStyle::Delimited,
            ),
        ]),
        TypeName::Optional(inner) => concat([
            literal("Option"),
            rust_layout::type_arguments(
                vec![lower(inner)?],
                rust_layout::single_type_argument_style(inner),
            ),
        ]),
        TypeName::Tuple(elements) => {
            rust_layout::tuple(elements.iter().map(lower).collect::<Result<Vec<_>, _>>()?)
        }
        TypeName::Reference {
            inner,
            mutable,
            lifetime,
        } => match lifetime {
            Some(lifetime) => reference_with_lifetime(lower(inner)?, *mutable, lifetime),
            None if *mutable => prefix("&mut ", lower(inner)?),
            None => prefix("&", lower(inner)?),
        },
        TypeName::Callable {
            parameters,
            returns,
        } => rust_layout::callable(
            lower_callable_parameters(parameters)?,
            lower_callable_returns(returns)?,
        ),
        TypeName::AssociatedType {
            base,
            qualifier,
            member,
        } => associated_qualified(
            lower(base)?,
            qualifier.as_deref().map(lower).transpose()?,
            member,
        ),
        TypeName::ImplTrait { bounds: values } => concat([
            literal("impl "),
            rust_layout::trait_bounds(values.iter().map(lower).collect::<Result<Vec<_>, _>>()?),
        ]),
        TypeName::DynTrait { bounds: values } => concat([
            literal("dyn "),
            rust_layout::trait_bounds(values.iter().map(lower).collect::<Result<Vec<_>, _>>()?),
        ]),
        TypeName::Wildcard {
            upper_bound: None,
            lower_bound: None,
        } => literal("_"),
        TypeName::Wildcard { .. } => Err(unsupported(
            "Rust bounded wildcards do not preserve upper or lower variance",
        ))?,
        TypeName::IntegerLiteral(_) => Err(unsupported(
            "integer singleton types are not supported by this language adapter",
        ))?,
        TypeName::StringLiteral(_) => {
            Err(unsupported("Rust has no string singleton type expression"))?
        }
        TypeName::StructuralObject(_) => Err(unsupported(
            "structural object types are not supported by this language adapter",
        ))?,
    })
}

#[cfg(test)]
assert_string_literal_rejection!("rs", "Rust has no string singleton type expression");

fn lower_application_arguments(
    arguments: &[TypeArgument],
) -> Result<Vec<CodeBlock>, SigilStitchError> {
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
        [] => Ok(literal("()")),
        [return_type] => lower(return_type),
        _ => Err(unsupported(
            "this language supports at most one callable return slot",
        )),
    }
}
