#![deny(deprecated)]

use crate::code_block::CodeBlock;
use crate::error::SigilStitchError;
use crate::lang::csharp_layout::{self, SingleTypeArgBreak};
use crate::spec::where_spec::TypeArgument;
use crate::type_name::TypeName;
use crate::type_name_lowering::structure::{concat, literal, name, qualified, terminal};

fn generic_delimited(
    base: CodeBlock,
    params: Vec<CodeBlock>,
    single_break: SingleTypeArgBreak,
) -> CodeBlock {
    concat([base, csharp_layout::type_arguments(params, single_break)])
}

fn postfix(inner: CodeBlock, suffix: &str) -> CodeBlock {
    concat([inner, literal(suffix)])
}

fn associated_dot(base: CodeBlock, member: &str) -> CodeBlock {
    concat([base, literal("."), name(member)])
}

fn unsupported(reason: &str) -> SigilStitchError {
    super::unsupported_type_name("cs", reason)
}

fn collections_generic(name: &str) -> CodeBlock {
    terminal(&TypeName::importable("System.Collections.Generic", name))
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
        TypeName::Array(inner) => generic_delimited(
            collections_generic("List"),
            vec![lower(inner)?],
            csharp_layout::single_type_arg_break(inner),
        ),
        TypeName::ReadonlyArray(inner) => generic_delimited(
            collections_generic("IReadOnlyList"),
            vec![lower(inner)?],
            csharp_layout::single_type_arg_break(inner),
        ),
        TypeName::Application { base, arguments } => {
            let single_break = match arguments.as_slice() {
                [TypeArgument::Single(single)] => csharp_layout::single_type_arg_break(single),
                _ => SingleTypeArgBreak::AllowBreak,
            };
            generic_delimited(
                lower(base)?,
                lower_application_arguments(arguments)?,
                single_break,
            )
        }
        TypeName::Union(_) => Err(unsupported("C# has no union type expression"))?,
        TypeName::Intersection(_) => Err(unsupported("C# has no intersection type expression"))?,
        TypeName::Pointer(inner) => postfix(lower(inner)?, "*"),
        TypeName::Slice(_) => Err(unsupported(
            "C# slice lowering requires a selected span type",
        ))?,
        TypeName::Map { .. } => Err(unsupported(
            "C# map lowering requires a selected dictionary type",
        ))?,
        TypeName::Optional(inner) => postfix(lower(inner)?, "?"),
        TypeName::Tuple(elements) if elements.is_empty() => {
            Err(unsupported("C# has no empty tuple type expression"))?
        }
        TypeName::Tuple(elements) if elements.len() == 1 => {
            Err(unsupported("C# has no single-element tuple syntax"))?
        }
        TypeName::Tuple(elements) => {
            csharp_layout::tuple_type(elements.iter().map(lower).collect::<Result<Vec<_>, _>>()?)
        }
        TypeName::Reference { .. } => Err(unsupported(
            "C# reference modifiers are declaration syntax, not type expressions",
        ))?,
        TypeName::Callable { .. } => Err(unsupported(
            "C# function types require a selected delegate type",
        ))?,
        TypeName::AssociatedType {
            base,
            qualifier: None,
            member,
        } => associated_dot(lower(base)?, member),
        TypeName::AssociatedType {
            qualifier: Some(_), ..
        } => Err(unsupported("C# nested types do not use a trait qualifier"))?,
        TypeName::ImplTrait { .. } => Err(unsupported("C# has no impl-trait type expression"))?,
        TypeName::DynTrait { .. } => Err(unsupported("C# has no dynamic-trait type expression"))?,
        TypeName::Wildcard { .. } => Err(unsupported("C# has no wildcard type expression"))?,
        TypeName::IntegerLiteral(_) => Err(unsupported(
            "integer singleton types are not supported by this language adapter",
        ))?,
        TypeName::StringLiteral(_) => {
            Err(unsupported("C# has no string singleton type expression"))?
        }
        TypeName::StructuralObject(_) => Err(unsupported(
            "structural object types are not supported by this language adapter",
        ))?,
    })
}

#[cfg(test)]
assert_string_literal_rejection!("cs", "C# has no string singleton type expression");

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
