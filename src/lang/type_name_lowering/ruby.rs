#![deny(deprecated)]

use crate::code_block::CodeBlock;
use crate::error::SigilStitchError;
use crate::type_name::TypeName;
use crate::type_name_lowering::structure::{qualified, terminal};

fn unsupported(reason: &str) -> SigilStitchError {
    super::unsupported_type_name("rb", reason)
}

pub(crate) fn lower(type_name: &TypeName) -> Result<CodeBlock, SigilStitchError> {
    match type_name {
        TypeName::Importable {
            module,
            name: imported_name,
            qualified: true,
            ..
        } => Ok(qualified(module, "::", imported_name)),
        TypeName::Importable { .. } | TypeName::Primitive(_) | TypeName::Raw(_) => {
            Ok(terminal(type_name))
        }
        TypeName::IntegerLiteral(_) => Err(unsupported(
            "integer singleton types are not supported by this language adapter",
        )),
        TypeName::StringLiteral(_) => {
            Err(unsupported("Ruby has no string singleton type expression"))
        }
        TypeName::StructuralObject(_) => Err(unsupported(
            "structural object types are not supported by this language adapter",
        )),
        _ => Err(unsupported(
            "compound type references have no Ruby representation",
        )),
    }
}

#[cfg(test)]
assert_string_literal_rejection!("rb", "Ruby has no string singleton type expression");
