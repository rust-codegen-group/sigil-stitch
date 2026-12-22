#![deny(deprecated)]

use crate::code_block::CodeBlock;
use crate::error::SigilStitchError;
use crate::type_name::TypeName;
use crate::type_name_lowering::structure::terminal;

fn unsupported(reason: &str) -> SigilStitchError {
    super::unsupported_type_name("js", reason)
}

pub(crate) fn lower(type_name: &TypeName) -> Result<CodeBlock, SigilStitchError> {
    match type_name {
        TypeName::Importable {
            qualified: true, ..
        } => Err(unsupported(
            "qualified type references have no JavaScript representation",
        )),
        TypeName::Importable { .. } | TypeName::Primitive(_) | TypeName::Raw(_) => {
            Ok(terminal(type_name))
        }
        TypeName::IntegerLiteral(_) => Err(unsupported(
            "integer singleton types are not supported by this language adapter",
        )),
        TypeName::StringLiteral(_) => Err(unsupported(
            "JavaScript has no string singleton type expression",
        )),
        TypeName::StructuralObject(_) => Err(unsupported(
            "structural object types are not supported by this language adapter",
        )),
        _ => Err(unsupported(
            "compound type references have no JavaScript representation",
        )),
    }
}

#[cfg(test)]
assert_string_literal_rejection!("js", "JavaScript has no string singleton type expression");
