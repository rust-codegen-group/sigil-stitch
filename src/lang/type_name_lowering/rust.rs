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

fn delimited(open: &str, items: Vec<CodeBlock>, separator: &str, close: &str) -> CodeBlock {
    surround(open, join(items, separator), close)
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

fn bounds(keyword: &str, values: Vec<CodeBlock>, separator: &str) -> CodeBlock {
    concat([literal(keyword), join(values, separator)])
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
        TypeName::Array(inner) => generic_wrap("Vec", vec![lower(inner)?], "<", ">"),
        TypeName::ReadonlyArray(_) => {
            Err(unsupported("Rust has no readonly vector type expression"))?
        }
        TypeName::Application { base, arguments } => generic_delimited(
            lower(base)?,
            lower_application_arguments(arguments)?,
            "<",
            ">",
        ),
        TypeName::Union(_) => Err(unsupported("Rust has no union type expression"))?,
        TypeName::Intersection(_) => Err(unsupported(
            "Rust trait bounds are not standalone intersection types",
        ))?,
        TypeName::Pointer(inner) => prefix("*const ", lower(inner)?),
        TypeName::Slice(inner) => delimited("&[", vec![lower(inner)?], "", "]"),
        TypeName::Map { key, value } => concat([
            std_collections("HashMap"),
            delimited_soft("<", vec![lower(key)?, lower(value)?], ",", ">"),
        ]),
        TypeName::Optional(inner) => generic_wrap("Option", vec![lower(inner)?], "<", ">"),
        TypeName::Tuple(elements) if elements.len() == 1 => {
            concat([literal("("), lower(&elements[0])?, literal(",)")])
        }
        TypeName::Tuple(elements) => delimited(
            "(",
            elements.iter().map(lower).collect::<Result<_, _>>()?,
            ", ",
            ")",
        ),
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
        } => concat([
            literal("fn"),
            delimited("(", lower_callable_parameters(parameters)?, ", ", ")"),
            literal(" -> "),
            lower_callable_returns(returns)?,
        ]),
        TypeName::AssociatedType {
            base,
            qualifier,
            member,
        } => associated_qualified(
            lower(base)?,
            qualifier.as_deref().map(lower).transpose()?,
            member,
        ),
        TypeName::ImplTrait { bounds: values } => bounds(
            "impl ",
            values.iter().map(lower).collect::<Result<_, _>>()?,
            " + ",
        ),
        TypeName::DynTrait { bounds: values } => bounds(
            "dyn ",
            values.iter().map(lower).collect::<Result<_, _>>()?,
            " + ",
        ),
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
