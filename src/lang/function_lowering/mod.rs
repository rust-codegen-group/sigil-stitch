//! Policy-free structural helpers for function declaration lowering.
//!
//! Language adapters choose every token and its relative order. These helpers
//! only keep `TypeName` and nested `CodeBlock` values structured while
//! accumulating source nodes. Function grammar is owned entirely by complete
//! language lowerers, including external adapters.

use crate::code_block::{CodeBlock, CodeBlockBuilder};
use crate::code_node::CodeNode;
use crate::error::{FunctionLoweringError, SigilStitchError};
use crate::spec::fun_spec::ValidatedFunction;
use crate::spec::parameter_spec::ParameterSpec;
use crate::spec::where_spec::{GenericParamView, WhereConstraint};
use crate::type_name::TypeName;

/// Structured signature accumulator with no language or grammar policy.
pub(crate) struct SignatureBuilder {
    nodes: Vec<CodeNode>,
}

pub(crate) fn inline_default_value(default: &CodeBlock) -> CodeBlock {
    default.clone().for_inline_composition()
}

impl SignatureBuilder {
    pub(crate) fn new() -> Self {
        Self { nodes: Vec::new() }
    }

    pub(crate) fn push_literal(&mut self, literal: &str) {
        for (index, part) in literal.split('\n').enumerate() {
            if index > 0 {
                self.nodes.push(CodeNode::Newline);
            }
            if !part.is_empty() {
                self.nodes.push(CodeNode::Literal(part.to_string()));
            }
        }
    }

    pub(crate) fn push_type(&mut self, type_name: &TypeName) {
        self.nodes.push(CodeNode::TypeRef(type_name.clone()));
    }

    pub(crate) fn push_code(&mut self, code: CodeBlock) {
        self.nodes.push(CodeNode::Nested(code));
    }

    pub(crate) fn push_nodes(&mut self, nodes: Vec<CodeNode>) {
        self.nodes.extend(nodes);
    }

    pub(crate) fn append_to(self, block: &mut CodeBlockBuilder) {
        block.push_nodes(self.nodes);
    }
}

pub(crate) fn tupled_parameter_list(
    parameters: &[ParameterSpec],
    mut emit_parameter: impl FnMut(&mut CodeBlockBuilder, &ParameterSpec),
) -> Result<CodeBlock, SigilStitchError> {
    let mut block = CodeBlock::builder();
    block.add("%>", ());
    for (index, parameter) in parameters.iter().enumerate() {
        if index > 0 {
            block.add(",%W", ());
        }
        emit_parameter(&mut block, parameter);
    }
    block.add("%<", ());
    block.build()
}

pub(crate) fn curried_parameter_list(
    parameters: &[ParameterSpec],
    mut emit_parameter: impl FnMut(&mut CodeBlockBuilder, &ParameterSpec),
) -> Result<CodeBlock, SigilStitchError> {
    let mut block = CodeBlock::builder();
    for (index, parameter) in parameters.iter().enumerate() {
        if index > 0 {
            block.add(" ", ());
        }
        block.add("(", ());
        emit_parameter(&mut block, parameter);
        block.add(")", ());
    }
    block.build()
}

/// Validate constraints for a language that lowers every subject onto a
/// declared type parameter.
///
/// The caller owns the grammar decision to use this helper. The helper only
/// checks the structural precondition shared by those lowering strategies.
pub(crate) fn validate_constraints_target_declared_type_params(
    language: &str,
    function_name: &str,
    type_params: &[GenericParamView<'_>],
    constraints: &[WhereConstraint],
) -> Result<(), SigilStitchError> {
    for constraint in constraints {
        let Some(subject) = constraint.parameter_subject_name() else {
            return Err(FunctionLoweringError::InvalidFunctionConstraintSubject {
                language: language.to_string(),
                function_name: function_name.to_string(),
                subject: format!("{:?}", constraint.subject()),
            }
            .into());
        };
        if !type_params.iter().any(|param| param.name() == subject) {
            return Err(FunctionLoweringError::InvalidFunctionConstraintSubject {
                language: language.to_string(),
                function_name: function_name.to_string(),
                subject: subject.to_string(),
            }
            .into());
        }
    }
    Ok(())
}

/// Merge explicit where constraints into declared type parameters.
///
/// Calling this helper is a language-local grammar decision; the helper only
/// performs the checked semantic transformation and preserves `TypeName`s.
pub(crate) fn type_params_with_inline_constraints<'a>(
    function: ValidatedFunction<'a>,
    language: &str,
) -> Result<Vec<GenericParamView<'a>>, SigilStitchError> {
    if function.where_constraints().is_empty() {
        return Ok(function.type_params());
    }

    let mut type_params = function.type_params().to_vec();
    for constraint in function.where_constraints() {
        let Some(subject) = constraint.parameter_subject_name() else {
            return Err(FunctionLoweringError::InvalidFunctionConstraintSubject {
                language: language.to_string(),
                function_name: function.name().to_string(),
                subject: format!("{:?}", constraint.subject()),
            }
            .into());
        };
        let Some(type_param) = type_params.iter_mut().find(|param| param.name() == subject) else {
            return Err(FunctionLoweringError::InvalidFunctionConstraintSubject {
                language: language.to_string(),
                function_name: function.name().to_string(),
                subject: subject.to_string(),
            }
            .into());
        };
        for bound in constraint.bounds() {
            if !type_param.bounds.contains(bound) {
                type_param.bounds.to_mut().push(bound.clone());
            }
        }
    }

    Ok(type_params)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::lang::cpp::Cpp;
    use crate::lang::ruby::Ruby;
    use crate::lang::scala::Scala;
    use crate::lang::swift::Swift;
    use crate::spec::fun_spec::FunSpec;
    use crate::spec::modifiers::DeclarationContext;
    use crate::spec::where_spec::{GenericParamDomain, GenericParamSpec};

    #[test]
    fn signature_builder_keeps_percent_literals_and_adjacent_angle_brackets_intact() {
        let mut signature = SignatureBuilder::new();
        signature.push_literal("");
        signature.push_literal("operator%");
        signature.push_literal("<");
        signature.push_literal("T>(%T %L %)\n");
        signature.push_code(CodeBlock::of("/* body */", ()).unwrap());
        signature.push_literal("\n");
        signature.push_type(&TypeName::primitive("int"));
        let mut block = CodeBlock::builder();
        signature.append_to(&mut block);
        let built = block.build().unwrap();
        let rendered = built.render_standalone(&Cpp::new(), 80).unwrap();
        assert_eq!(rendered, "operator%<T>(%T %L %)\n/* body */\nint");

        for marker in ["%>", "%<"] {
            let mut invalid = SignatureBuilder::new();
            invalid.push_literal(&format!("bad {marker} marker"));
            let mut invalid_block = CodeBlock::builder();
            invalid.append_to(&mut invalid_block);
            assert!(matches!(
                invalid_block.build(),
                Err(SigilStitchError::Format { source: crate::error::FormatError::UnresolvedIndentMarker { marker: actual, .. } })
                    if actual == marker
            ));
        }
    }

    #[test]
    fn function_lowerers_accept_percent_in_operator_names_and_suffixes() {
        let cpp = Cpp::new();
        let cpp_op = FunSpec::builder("operator%")
            .add_param(ParameterSpec::new("rhs", TypeName::primitive("int")).unwrap())
            .returns(vec![TypeName::primitive("int")])
            .suffix("const /* 100% */")
            .body(CodeBlock::of("return rhs;", ()).unwrap())
            .build()
            .unwrap();
        let cpp_out = cpp_op
            .emit(&cpp, DeclarationContext::Member)
            .unwrap()
            .render_standalone(&cpp, 80)
            .unwrap();
        assert!(
            cpp_out.contains("int operator%(int rhs) const /* 100% */"),
            "{cpp_out}"
        );

        let swift = Swift::new();
        let swift_op = FunSpec::builder("%")
            .add_generic_param(
                GenericParamSpec::new("T", GenericParamDomain::Single { kind: None }).unwrap(),
            )
            .add_param(ParameterSpec::new("lhs", TypeName::parameter("T")).unwrap())
            .add_param(ParameterSpec::new("rhs", TypeName::parameter("T")).unwrap())
            .returns(vec![TypeName::parameter("T")])
            .body(CodeBlock::of("return lhs", ()).unwrap())
            .build()
            .unwrap();
        let swift_out = swift_op
            .emit(&swift, DeclarationContext::TopLevel)
            .unwrap()
            .render_standalone(&swift, 80)
            .unwrap();
        assert!(
            swift_out.contains("func %<T>(lhs: T, rhs: T) -> T"),
            "{swift_out}"
        );

        let scala = Scala::new();
        let scala_op = FunSpec::builder("%")
            .add_param(ParameterSpec::new("rhs", TypeName::primitive("Int")).unwrap())
            .returns(vec![TypeName::primitive("Int")])
            .body(CodeBlock::of("rhs", ()).unwrap())
            .build()
            .unwrap();
        let scala_out = scala_op
            .emit(&scala, DeclarationContext::Member)
            .unwrap()
            .render_standalone(&scala, 80)
            .unwrap();
        assert!(scala_out.contains("def %(rhs: Int): Int"), "{scala_out}");

        let ruby = Ruby::new();
        let ruby_op = FunSpec::builder("%")
            .add_param(ParameterSpec::new("other", TypeName::primitive("")).unwrap())
            .body(CodeBlock::of("other", ()).unwrap())
            .build()
            .unwrap();
        let ruby_out = ruby_op
            .emit(&ruby, DeclarationContext::Member)
            .unwrap()
            .render_standalone(&ruby, 80)
            .unwrap();
        assert!(ruby_out.contains("def %(other)"), "{ruby_out}");
    }
}
