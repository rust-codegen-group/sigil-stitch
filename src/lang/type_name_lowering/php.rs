#![deny(deprecated)]

use crate::code_block::CodeBlock;
use crate::error::SigilStitchError;
use crate::type_name::TypeName;
use crate::type_name_lowering::structure::{concat, literal, qualified, terminal};

fn compact_infix(items: Vec<CodeBlock>, separator: &str) -> CodeBlock {
    let mut parts = Vec::with_capacity(items.len().saturating_mul(2));
    for (index, item) in items.into_iter().enumerate() {
        if index > 0 {
            parts.push(literal(separator));
        }
        parts.push(item);
    }
    concat(parts)
}

fn prefix(prefix: &str, inner: CodeBlock) -> CodeBlock {
    concat([literal(prefix), inner])
}

fn union_member(type_name: &TypeName) -> Result<CodeBlock, SigilStitchError> {
    match type_name {
        TypeName::Optional(inner) if matches!(inner.as_ref(), TypeName::Optional(_)) => {
            union_member(inner)
        }
        TypeName::Optional(inner) => Ok(compact_infix(
            vec![union_member(inner)?, literal("null")],
            "|",
        )),
        TypeName::Intersection(_) => Ok(concat([literal("("), lower(type_name)?, literal(")")])),
        _ => lower(type_name),
    }
}

fn intersection_member(type_name: &TypeName) -> Result<CodeBlock, SigilStitchError> {
    if matches!(type_name, TypeName::Union(_) | TypeName::Optional(_)) {
        return Err(unsupported(
            "PHP intersection types cannot contain a union member",
        ));
    }
    lower(type_name)
}

fn unsupported(reason: &str) -> SigilStitchError {
    super::unsupported_type_name("php", reason)
}

pub(crate) fn lower(type_name: &TypeName) -> Result<CodeBlock, SigilStitchError> {
    Ok(match type_name {
        TypeName::Importable {
            module,
            name,
            qualified: true,
            ..
        } => qualified(module, "\\", name),
        TypeName::Importable { .. } | TypeName::Primitive(_) | TypeName::Raw(_) => {
            terminal(type_name)
        }
        TypeName::Parameter(value) => literal(value.clone()),
        TypeName::Array(_) | TypeName::ReadonlyArray(_) => Err(unsupported(
            "PHP array element types require a documentation-type context",
        ))?,
        TypeName::Union(members) => compact_infix(
            members.iter().map(union_member).collect::<Result<_, _>>()?,
            "|",
        ),
        TypeName::Intersection(members) => compact_infix(
            members
                .iter()
                .map(intersection_member)
                .collect::<Result<_, _>>()?,
            "&",
        ),
        TypeName::Pointer(_) => Err(unsupported("PHP has no pointer type expression"))?,
        TypeName::Slice(_) => Err(unsupported("PHP has no slice type expression"))?,
        TypeName::Map { .. } => Err(unsupported(
            "PHP map key and value types require a documentation-type context",
        ))?,
        TypeName::Optional(inner) if matches!(inner.as_ref(), TypeName::Optional(_)) => {
            lower(inner)?
        }
        TypeName::Optional(inner)
            if matches!(
                inner.as_ref(),
                TypeName::Union(_) | TypeName::Intersection(_)
            ) =>
        {
            union_member(type_name)?
        }
        TypeName::Optional(inner) => prefix("?", lower(inner)?),
        TypeName::Tuple(_) => Err(unsupported("PHP has no tuple type expression"))?,
        TypeName::Reference { .. } => Err(unsupported(
            "PHP references are declaration syntax, not type expressions",
        ))?,
        TypeName::AssociatedType { .. } => {
            Err(unsupported("PHP has no associated-type expression"))?
        }
        TypeName::ImplTrait { .. } => Err(unsupported("PHP has no impl-trait type expression"))?,
        TypeName::DynTrait { .. } => Err(unsupported("PHP has no dynamic-trait type expression"))?,
        TypeName::Wildcard { .. } => Err(unsupported("PHP has no wildcard type expression"))?,
        TypeName::IntegerLiteral(_) => Err(unsupported(
            "integer singleton types are not supported by this language adapter",
        ))?,
        TypeName::StringLiteral(_) => {
            Err(unsupported("PHP has no string singleton type expression"))?
        }
        TypeName::StructuralObject(_) => Err(unsupported(
            "structural object types are not supported by this language adapter",
        ))?,
        TypeName::Application { .. } | TypeName::Callable { .. } => Err(unsupported(
            "PHP modern type expressions are not supported in this position",
        ))?,
    })
}

#[cfg(test)]
assert_string_literal_rejection!("php", "PHP has no string singleton type expression");
