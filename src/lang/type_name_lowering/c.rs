#![deny(deprecated)]

use crate::code_block::CodeBlock;
use crate::error::SigilStitchError;
use crate::type_name::TypeName;
use crate::type_name_lowering::structure::{concat, literal, terminal};

fn postfix(inner: CodeBlock, suffix: &str) -> CodeBlock {
    concat([inner, literal(suffix)])
}

fn surround_type(prefix_text: &str, inner: CodeBlock, suffix: &str) -> CodeBlock {
    concat([literal(prefix_text), inner, literal(suffix)])
}

fn unsupported(reason: &str) -> SigilStitchError {
    super::unsupported_type_name("c", reason)
}

pub(crate) fn lower(type_name: &TypeName) -> Result<CodeBlock, SigilStitchError> {
    Ok(match type_name {
        TypeName::Importable {
            qualified: true, ..
        } => {
            return Err(unsupported(
                "qualified type references have no C representation",
            ));
        }
        TypeName::Importable { .. } | TypeName::Primitive(_) | TypeName::Raw(_) => {
            terminal(type_name)
        }
        TypeName::Parameter(value) => literal(value.clone()),
        TypeName::Array(_) => Err(unsupported(
            "array declarators require an owning C declaration",
        ))?,
        TypeName::ReadonlyArray(_) => Err(unsupported(
            "C has no standalone readonly-array type expression",
        ))?,
        TypeName::Union(_) => Err(unsupported("C has no union type expression"))?,
        TypeName::Intersection(_) => Err(unsupported("C has no intersection type expression"))?,
        TypeName::Pointer(inner) => postfix(lower(inner)?, "*"),
        TypeName::Slice(_) => Err(unsupported("C has no slice type expression"))?,
        TypeName::Map { .. } => Err(unsupported("C has no map type expression"))?,
        TypeName::Optional(inner) => postfix(lower(inner)?, "*"),
        TypeName::Tuple(_) => Err(unsupported("C has no tuple type expression"))?,
        TypeName::Reference {
            inner,
            mutable,
            lifetime,
        } => match lifetime {
            Some(_) => Err(unsupported("C references cannot carry lifetimes"))?,
            None if *mutable => postfix(lower(inner)?, "*"),
            None => surround_type("const ", lower(inner)?, "*"),
        },
        TypeName::AssociatedType { .. } => Err(unsupported("C has no associated-type expression"))?,
        TypeName::ImplTrait { .. } => Err(unsupported("C has no impl-trait type expression"))?,
        TypeName::DynTrait { .. } => Err(unsupported("C has no dynamic-trait type expression"))?,
        TypeName::Wildcard { .. } => Err(unsupported("C has no wildcard type expression"))?,
        TypeName::IntegerLiteral(_) => Err(unsupported(
            "integer singleton types are not supported by this language adapter",
        ))?,
        TypeName::StringLiteral(_) => {
            Err(unsupported("C has no string singleton type expression"))?
        }
        TypeName::StructuralObject(_) => Err(unsupported(
            "structural object types are not supported by this language adapter",
        ))?,
        TypeName::Application { .. } | TypeName::Callable { .. } => Err(unsupported(
            "C does not support the modern structured type expression",
        ))?,
    })
}

#[cfg(test)]
assert_string_literal_rejection!("c", "C has no string singleton type expression");
