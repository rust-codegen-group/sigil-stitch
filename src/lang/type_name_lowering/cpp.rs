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

fn prefix(prefix: &str, inner: CodeBlock) -> CodeBlock {
    concat([literal(prefix), inner])
}

fn postfix(inner: CodeBlock, suffix: &str) -> CodeBlock {
    concat([inner, literal(suffix)])
}

fn surround_type(prefix_text: &str, inner: CodeBlock, suffix: &str) -> CodeBlock {
    concat([literal(prefix_text), inner, literal(suffix)])
}

fn delimited(open: &str, items: Vec<CodeBlock>, separator: &str, close: &str) -> CodeBlock {
    surround(open, join(items, separator), close)
}

fn unsupported(reason: &str) -> SigilStitchError {
    super::unsupported_type_name("cpp", reason)
}

fn standard_library_type(header: &str, name: &str) -> CodeBlock {
    terminal(&TypeName::importable(header, &format!("std::{name}")))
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
            standard_library_type("vector", "vector"),
            delimited_soft("<", vec![lower(inner)?], ",", ">"),
        ]),
        TypeName::ReadonlyArray(inner) => prefix(
            "const ",
            concat([
                standard_library_type("vector", "vector"),
                delimited_soft("<", vec![lower(inner)?], ",", ">"),
            ]),
        ),
        TypeName::Application { base, arguments } => generic_delimited(
            lower(base)?,
            arguments
                .iter()
                .map(|argument| match argument {
                    TypeArgument::Single(value) => lower(value),
                    TypeArgument::Expansion { pattern } => Ok(postfix(lower(pattern)?, "...")),
                })
                .collect::<Result<_, SigilStitchError>>()?,
            "<",
            ">",
        ),
        TypeName::Union(_) => Err(unsupported("C++ has no union type expression"))?,
        TypeName::Intersection(_) => Err(unsupported("C++ has no intersection type expression"))?,
        TypeName::Pointer(inner) => postfix(lower(inner)?, "*"),
        TypeName::Slice(_) => Err(unsupported(
            "C++ slice lowering requires a selected span type",
        ))?,
        TypeName::Map { key, value } => concat([
            standard_library_type("map", "map"),
            delimited_soft("<", vec![lower(key)?, lower(value)?], ",", ">"),
        ]),
        TypeName::Optional(inner) => concat([
            standard_library_type("optional", "optional"),
            delimited_soft("<", vec![lower(inner)?], ",", ">"),
        ]),
        TypeName::Tuple(elements) => concat([
            standard_library_type("tuple", "tuple"),
            delimited_soft(
                "<",
                elements.iter().map(lower).collect::<Result<_, _>>()?,
                ",",
                ">",
            ),
        ]),
        TypeName::Reference {
            inner,
            mutable,
            lifetime,
        } => match lifetime {
            Some(_) => Err(unsupported("C++ references cannot carry lifetimes"))?,
            None if *mutable => postfix(lower(inner)?, "&"),
            None => surround_type("const ", lower(inner)?, "&"),
        },
        TypeName::Callable {
            parameters,
            returns,
        } => concat([
            standard_library_type("functional", "function"),
            literal("<"),
            lower_callable_returns(returns)?,
            delimited("(", lower_callable_parameters(parameters)?, ", ", ")"),
            literal(">"),
        ]),
        TypeName::AssociatedType {
            base,
            qualifier: None,
            member,
        } => concat([lower(base)?, literal("::"), name(member)]),
        TypeName::AssociatedType {
            qualifier: Some(_), ..
        } => Err(unsupported(
            "C++ associated types do not use a trait qualifier",
        ))?,
        TypeName::ImplTrait { .. } => Err(unsupported("C++ has no impl-trait type expression"))?,
        TypeName::DynTrait { .. } => Err(unsupported("C++ has no dynamic-trait type expression"))?,
        TypeName::Wildcard { .. } => Err(unsupported("C++ has no wildcard type expression"))?,
        TypeName::IntegerLiteral(_) => Err(unsupported(
            "integer singleton types are not supported by this language adapter",
        ))?,
        TypeName::StringLiteral(_) => {
            Err(unsupported("C++ has no string singleton type expression"))?
        }
        TypeName::StructuralObject(_) => Err(unsupported(
            "structural object types are not supported by this language adapter",
        ))?,
    })
}

#[cfg(test)]
assert_string_literal_rejection!("cpp", "C++ has no string singleton type expression");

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
        [] => Ok(literal("void")),
        [return_type] => lower(return_type),
        _ => Err(unsupported(
            "this language supports at most one callable return slot",
        )),
    }
}
