use crate::code_block::{CodeBlock, structure_violation};
use crate::code_node::CodeNode;
use crate::error::{SigilStitchError, SourcePreparationError};
use crate::import::module_path_violation;
use crate::type_name::TypeName;
use crate::type_name_lowering::DiagnosticPath;

/// References that may reach the renderer without target-specific grammar.
pub(crate) fn is_terminal_type(type_name: &TypeName) -> bool {
    match type_name {
        TypeName::Primitive(_) | TypeName::Raw(_) => true,
        TypeName::Importable { qualified, .. } => !qualified,
        TypeName::Array(_)
        | TypeName::ReadonlyArray(_)
        | TypeName::Parameter(_)
        | TypeName::Application { .. }
        | TypeName::Union(_)
        | TypeName::Intersection(_)
        | TypeName::Pointer(_)
        | TypeName::Slice(_)
        | TypeName::Map { .. }
        | TypeName::Optional(_)
        | TypeName::Tuple(_)
        | TypeName::Reference { .. }
        | TypeName::AssociatedType { .. }
        | TypeName::ImplTrait { .. }
        | TypeName::DynTrait { .. }
        | TypeName::Wildcard { .. }
        | TypeName::Callable { .. }
        | TypeName::StructuralObject(_)
        | TypeName::StringLiteral(_)
        | TypeName::IntegerLiteral(_) => false,
    }
}

pub(crate) fn validate_type_name(
    type_name: &TypeName,
    path: &DiagnosticPath,
) -> Result<(), SigilStitchError> {
    fn invalid(path: &DiagnosticPath, reason: impl Into<String>) -> SigilStitchError {
        SourcePreparationError::InvalidTypeName {
            context: path.to_string(),
            reason: reason.into(),
        }
        .into()
    }

    fn non_blank(
        value: &str,
        path: &DiagnosticPath,
        subject: &str,
    ) -> Result<(), SigilStitchError> {
        if value.trim().is_empty() {
            return Err(invalid(path, format!("{subject} must not be blank")));
        }
        Ok(())
    }

    fn no_controls(
        value: &str,
        path: &DiagnosticPath,
        subject: &str,
    ) -> Result<(), SigilStitchError> {
        if value
            .chars()
            .any(|character| character.is_control() || matches!(character, '\u{2028}' | '\u{2029}'))
        {
            return Err(invalid(
                path,
                format!("{subject} must not contain control characters"),
            ));
        }
        Ok(())
    }

    match type_name {
        TypeName::Importable {
            module,
            name,
            alias,
            ..
        } => {
            if let Some(violation) = module_path_violation(module) {
                return Err(SourcePreparationError::InvalidTypeModulePath {
                    context: path.to_string(),
                    path: module.clone(),
                    violation,
                }
                .into());
            }
            non_blank(name, path, "imported name")?;
            no_controls(name, path, "imported name")?;
            if let Some(alias) = alias {
                non_blank(alias, path, "preferred alias")?;
                no_controls(alias, path, "preferred alias")?;
            }
        }
        TypeName::Primitive(name) => {
            non_blank(name, path, "primitive spelling")?;
            if name.contains(['\r', '\n', '\0', '\u{2028}', '\u{2029}'])
                || name
                    .chars()
                    .any(|character| character.is_control() && !character.is_whitespace())
            {
                return Err(invalid(
                    path,
                    "primitive spelling contains an invalid control character or line break",
                ));
            }
        }
        TypeName::Raw(raw) => {
            non_blank(raw, path, "raw spelling")?;
            if raw.contains('\0')
                || raw
                    .chars()
                    .any(|character| character.is_control() && !character.is_whitespace())
            {
                return Err(invalid(
                    path,
                    "raw spelling contains an invalid control character",
                ));
            }
        }
        TypeName::StringLiteral(_) => {}
        TypeName::IntegerLiteral(value) => {
            let magnitude = value.strip_prefix('-').unwrap_or(value);
            if value != "0"
                && (magnitude.is_empty()
                    || magnitude.starts_with('0')
                    || !magnitude.bytes().all(|byte| byte.is_ascii_digit()))
            {
                return Err(invalid(
                    path,
                    "integer singleton value must be canonical ASCII decimal: 0 or -?[1-9][0-9]*",
                ));
            }
        }
        TypeName::Array(inner) => validate_type_name(inner, &path.child("array.inner"))?,
        TypeName::ReadonlyArray(inner) => {
            validate_type_name(inner, &path.child("readonly_array.inner"))?
        }
        TypeName::Pointer(inner) => validate_type_name(inner, &path.child("pointer.inner"))?,
        TypeName::Slice(inner) => validate_type_name(inner, &path.child("slice.inner"))?,
        TypeName::Optional(inner) => validate_type_name(inner, &path.child("optional.inner"))?,
        TypeName::Reference {
            inner, lifetime, ..
        } => {
            validate_type_name(inner, &path.child("reference.inner"))?;
            if let Some(lifetime) = lifetime {
                non_blank(lifetime, path, "lifetime")?;
                no_controls(lifetime, path, "lifetime")?;
            }
        }
        TypeName::Parameter(name) => {
            non_blank(name, path, "type parameter reference")?;
            no_controls(name, path, "type parameter reference")?;
        }
        TypeName::Application { base, arguments } => {
            validate_type_name(base, &path.child("application.base"))?;
            for (index, argument) in arguments.iter().enumerate() {
                let argument_path = path.indexed("application.arguments", index);
                match argument {
                    crate::spec::where_spec::TypeArgument::Single(value)
                    | crate::spec::where_spec::TypeArgument::Expansion { pattern: value } => {
                        validate_type_name(value, &argument_path)?
                    }
                }
            }
        }
        TypeName::Union(members) => {
            validate_non_empty_types(members, path, "union", "union")?;
        }
        TypeName::Intersection(members) => {
            validate_non_empty_types(members, path, "intersection", "intersection")?;
        }
        TypeName::Tuple(elements) => {
            for (index, element) in elements.iter().enumerate() {
                validate_type_name(element, &path.indexed("tuple", index))?;
            }
        }
        TypeName::Map { key, value } => {
            validate_type_name(key, &path.child("map.key"))?;
            validate_type_name(value, &path.child("map.value"))?;
        }
        TypeName::Callable {
            parameters,
            returns,
        } => {
            validate_callable_signature(parameters, returns, path)?;
        }
        TypeName::StructuralObject(members) => {
            for (index, member) in members.iter().enumerate() {
                let member_path = path.indexed("structural_object.members", index);
                match member {
                    crate::type_name::StructuralObjectMember::Property { type_name, .. } => {
                        validate_type_name(type_name, &member_path.child("type"))?;
                    }
                    crate::type_name::StructuralObjectMember::Method {
                        parameters,
                        returns,
                        ..
                    } => {
                        validate_callable_signature(parameters, returns, &member_path)?;
                    }
                }
            }
        }
        TypeName::AssociatedType {
            base,
            qualifier,
            member,
        } => {
            validate_type_name(base, &path.child("associated.base"))?;
            if let Some(qualifier) = qualifier {
                validate_type_name(qualifier, &path.child("associated.qualifier"))?;
            }
            non_blank(member, path, "associated member")?;
            no_controls(member, path, "associated member")?;
        }
        TypeName::ImplTrait { bounds } => {
            validate_non_empty_types(bounds, path, "impl_trait", "bounds")?;
        }
        TypeName::DynTrait { bounds } => {
            validate_non_empty_types(bounds, path, "dyn_trait", "bounds")?;
        }
        TypeName::Wildcard {
            upper_bound,
            lower_bound,
        } => {
            if upper_bound.is_some() && lower_bound.is_some() {
                return Err(invalid(
                    path,
                    "wildcard cannot have both upper and lower bounds",
                ));
            }
            if let Some(bound) = upper_bound {
                validate_type_name(bound, &path.child("wildcard.upper"))?;
            }
            if let Some(bound) = lower_bound {
                validate_type_name(bound, &path.child("wildcard.lower"))?;
            }
        }
    }

    Ok(())
}

fn validate_callable_signature(
    parameters: &[crate::spec::where_spec::CallableParam],
    returns: &[TypeName],
    path: &DiagnosticPath,
) -> Result<(), SigilStitchError> {
    for (index, parameter) in parameters.iter().enumerate() {
        let parameter_path = path.indexed("callable.parameters", index);
        match parameter {
            crate::spec::where_spec::CallableParam::Single { type_name, .. } => {
                validate_type_name(type_name, &parameter_path.child("type"))?;
            }
            crate::spec::where_spec::CallableParam::Repeated { element_type, .. } => {
                validate_type_name(element_type, &parameter_path.child("element"))?;
            }
            crate::spec::where_spec::CallableParam::Expansion { pattern, .. } => {
                validate_type_name(pattern, &parameter_path.child("pattern"))?;
            }
        }
    }
    for (index, return_type) in returns.iter().enumerate() {
        validate_type_name(return_type, &path.indexed("callable.returns", index))?;
    }
    Ok(())
}

fn validate_non_empty_types(
    values: &[TypeName],
    path: &DiagnosticPath,
    edge: &str,
    subject: &str,
) -> Result<(), SigilStitchError> {
    if values.is_empty() {
        return Err(SourcePreparationError::InvalidTypeName {
            context: path.to_string(),
            reason: format!("{subject} must not be empty"),
        }
        .into());
    }
    for (index, value) in values.iter().enumerate() {
        validate_type_name(value, &path.indexed(edge, index))?;
    }
    Ok(())
}

pub(crate) fn validate_lowered_block(
    block: &CodeBlock,
    language: &str,
    path: &DiagnosticPath,
) -> Result<(), SigilStitchError> {
    fn invalid(
        language: &str,
        path: &DiagnosticPath,
        reason: impl Into<String>,
    ) -> SigilStitchError {
        SourcePreparationError::InvalidTypeNameLowering {
            language: language.to_string(),
            context: path.to_string(),
            reason: reason.into(),
        }
        .into()
    }

    if block.is_empty() {
        return Err(invalid(language, path, "output must not be empty"));
    }
    if let Some(violation) = structure_violation(&block.nodes) {
        return Err(SourcePreparationError::InvalidTypeNameStructure {
            language: language.to_owned(),
            context: path.to_string(),
            violation,
        }
        .into());
    }

    fn walk(
        nodes: &[CodeNode],
        language: &str,
        path: &DiagnosticPath,
    ) -> Result<(), SigilStitchError> {
        for (index, node) in nodes.iter().enumerate() {
            let node_path = path.node(index);
            match node {
                CodeNode::Literal(text) | CodeNode::InlineLiteral(text) => {
                    if text.contains(['\r', '\n', '\0'])
                        || text
                            .chars()
                            .any(|character| character.is_control() && !character.is_whitespace())
                    {
                        return Err(invalid(
                            language,
                            &node_path,
                            "text contains an invalid control character",
                        ));
                    }
                }
                CodeNode::NameRef(name) => {
                    if name.trim().is_empty() || name.chars().any(char::is_control) {
                        return Err(invalid(
                            language,
                            &node_path,
                            "semantic name must be non-blank and control-free",
                        ));
                    }
                }
                CodeNode::StringLit(_)
                | CodeNode::SoftBreak
                | CodeNode::Indent
                | CodeNode::Dedent => {}
                CodeNode::TypeRef(type_name) => {
                    validate_type_name(type_name, &node_path)?;
                    if !is_terminal_type(type_name) {
                        return Err(invalid(
                            language,
                            &node_path,
                            "only primitive, raw, and unqualified importable terminal references may remain",
                        ));
                    }
                }
                CodeNode::Nested(block) => {
                    if block.is_empty() {
                        return Err(invalid(
                            language,
                            &node_path,
                            "nested block must not be empty",
                        ));
                    }
                    walk(&block.nodes, language, &path.nested(index))?;
                }
                CodeNode::Layout(layout) => {
                    if matches!(
                        layout.recipe(),
                        crate::code_node::LayoutRecipe::LineSuffix(_)
                            | crate::code_node::LayoutRecipe::LineSuffixBoundary
                            | crate::code_node::LayoutRecipe::TabColumn { .. }
                            | crate::code_node::LayoutRecipe::TabRow { .. }
                    ) {
                        return Err(invalid(
                            language,
                            &node_path,
                            "line suffix or tabular alignment layout is not valid inside one type expression",
                        ));
                    }
                    if layout.nodes().is_empty() {
                        return Err(invalid(language, &node_path, "layout must not be empty"));
                    }
                    if !layout.has_valid_edge_structure() {
                        return Err(SourcePreparationError::InvalidTypeNameStructure {
                            language: language.to_owned(),
                            context: node_path.to_string(),
                            violation: crate::error::StructureViolation::MalformedLayoutEdges,
                        }
                        .into());
                    }
                    let mut invalid_text = false;
                    layout.for_each_text_field(|text, _| {
                        if text.contains(['\r', '\n', '\0']) {
                            invalid_text = true;
                        }
                    });
                    if invalid_text {
                        return Err(invalid(
                            language,
                            &node_path,
                            "layout text contains a line break",
                        ));
                    }
                    walk(layout.nodes(), language, &path.nested(index))?;
                }
                CodeNode::Sequence(children) => {
                    if children.is_empty() {
                        return Err(invalid(language, &node_path, "sequence must not be empty"));
                    }
                    walk(children, language, &path.sequence(index))?;
                }
                CodeNode::FloatValue(_)
                | CodeNode::VerbatimStr(_)
                | CodeNode::Comment(_)
                | CodeNode::Attribute(_)
                | CodeNode::StatementBegin
                | CodeNode::StatementEnd
                | CodeNode::Newline
                | CodeNode::BlockOpenIntent { .. }
                | CodeNode::BlockCloseIntent { .. }
                | CodeNode::BranchCloseIntent { .. } => {
                    return Err(invalid(
                        language,
                        &node_path,
                        "node is not valid inside one type expression",
                    ));
                }
            }
        }
        Ok(())
    }

    walk(&block.nodes, language, path)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::code_node::BlockIntent;
    use crate::error::{ModulePathViolation, StructureViolation};

    fn block(nodes: Vec<CodeNode>) -> CodeBlock {
        CodeBlock { nodes }
    }

    fn validate(block: &CodeBlock) -> Result<(), SigilStitchError> {
        validate_lowered_block(block, "test", &DiagnosticPath::root("root"))
    }

    fn representative_nodes() -> Vec<CodeNode> {
        vec![
            CodeNode::Literal("literal".to_string()),
            CodeNode::TypeRef(TypeName::primitive("u32")),
            CodeNode::NameRef("Name".to_string()),
            CodeNode::StringLit("value".to_string()),
            CodeNode::VerbatimStr("value".to_string()),
            CodeNode::InlineLiteral("inline".to_string()),
            CodeNode::Nested(block(vec![CodeNode::Literal("nested".to_string())])),
            CodeNode::Comment("comment".to_string()),
            CodeNode::Attribute("attribute".to_string()),
            CodeNode::SoftBreak,
            CodeNode::Indent,
            CodeNode::Dedent,
            CodeNode::StatementBegin,
            CodeNode::StatementEnd,
            CodeNode::Newline,
            CodeNode::BlockOpenIntent {
                condition: "if value".to_string(),
                intent: BlockIntent::If,
            },
            CodeNode::BlockCloseIntent {
                condition: "if value".to_string(),
                intent: BlockIntent::If,
            },
            CodeNode::BranchCloseIntent {
                condition: "else".to_string(),
                intent: BlockIntent::Else,
            },
            CodeNode::Sequence(vec![CodeNode::Literal("sequence".to_string())]),
            CodeNode::FloatValue(crate::float_value::FloatValue::Binary32(0)),
        ]
    }

    fn allowed_inside_type_expression(node: &CodeNode) -> bool {
        match node {
            CodeNode::Literal(_)
            | CodeNode::TypeRef(_)
            | CodeNode::NameRef(_)
            | CodeNode::StringLit(_)
            | CodeNode::InlineLiteral(_)
            | CodeNode::Nested(_)
            | CodeNode::Layout(_)
            | CodeNode::SoftBreak
            | CodeNode::Indent
            | CodeNode::Dedent
            | CodeNode::Sequence(_) => true,
            CodeNode::FloatValue(_)
            | CodeNode::VerbatimStr(_)
            | CodeNode::Comment(_)
            | CodeNode::Attribute(_)
            | CodeNode::StatementBegin
            | CodeNode::StatementEnd
            | CodeNode::Newline
            | CodeNode::BlockOpenIntent { .. }
            | CodeNode::BlockCloseIntent { .. }
            | CodeNode::BranchCloseIntent { .. } => false,
        }
    }

    #[test]
    fn every_code_node_variant_has_an_explicit_lowered_output_classification() {
        for node in representative_nodes() {
            if matches!(node, CodeNode::Indent | CodeNode::Dedent) {
                continue;
            }
            let allowed = allowed_inside_type_expression(&node);
            let result = validate(&block(vec![node]));
            assert_eq!(
                result.is_ok(),
                allowed,
                "node classification disagrees with lowered-output validation: {result:?}"
            );
        }

        assert!(validate(&block(vec![CodeNode::Indent, CodeNode::Dedent])).is_ok());
    }

    #[test]
    fn lowered_output_preserves_structure_violations_and_the_type_occurrence() {
        let unbalanced = validate(&block(vec![CodeNode::Indent])).unwrap_err();
        assert_eq!(
            unbalanced.source_preparation(),
            Some(&SourcePreparationError::InvalidTypeNameStructure {
                language: "test".to_owned(),
                context: "root".to_owned(),
                violation: StructureViolation::UnbalancedIndent { depth: 1 },
            })
        );
        let unresolved = validate(&block(vec![CodeNode::Literal("%<".to_owned())])).unwrap_err();
        assert_eq!(
            unresolved.source_preparation(),
            Some(&SourcePreparationError::InvalidTypeNameStructure {
                language: "test".to_owned(),
                context: "root".to_owned(),
                violation: StructureViolation::UnresolvedIndentMarker {
                    marker: "%<".to_owned(),
                    context: "format literal".to_owned(),
                },
            })
        );
        assert_ne!(unbalanced, unresolved);
    }

    #[test]
    fn invalid_module_paths_retain_the_type_occurrence_and_utf8_byte_offset() {
        let type_name = TypeName::array(TypeName::importable("α;module", "Item"));
        let error = validate_type_name(&type_name, &DiagnosticPath::root("root")).unwrap_err();
        assert_eq!(
            error.source_preparation(),
            Some(&SourcePreparationError::InvalidTypeModulePath {
                context: "root.array.inner".to_owned(),
                path: "α;module".to_owned(),
                violation: ModulePathViolation::InvalidCharacter {
                    character: ';',
                    offset: 2
                },
            })
        );
    }

    #[test]
    fn lowered_output_rejects_empty_blocks_and_sequences() {
        for invalid in [
            block(vec![]),
            block(vec![CodeNode::Sequence(vec![])]),
            block(vec![
                CodeNode::Literal("value".to_string()),
                CodeNode::Nested(block(vec![])),
            ]),
        ] {
            assert!(matches!(
                validate(&invalid).unwrap_err().source_preparation(),
                Some(SourcePreparationError::InvalidTypeNameLowering { .. })
            ));
        }
    }

    #[test]
    fn lowered_output_accepts_only_terminal_type_references() {
        let terminals = [
            TypeName::primitive("u32"),
            TypeName::raw("Target.Type"),
            TypeName::importable("module", "Imported"),
        ];
        for terminal in terminals {
            assert!(validate(&block(vec![CodeNode::TypeRef(terminal)])).is_ok());
        }

        let non_terminals = [
            TypeName::array(TypeName::primitive("u32")),
            TypeName::qualified("module", "Qualified"),
            TypeName::integer_literal("200"),
        ];
        for non_terminal in non_terminals {
            assert!(matches!(
                validate(&block(vec![CodeNode::TypeRef(non_terminal)])).unwrap_err().source_preparation(),
                Some(SourcePreparationError::InvalidTypeNameLowering { reason, .. })
                    if reason.contains("terminal references")
            ));
        }
    }

    #[test]
    fn lowered_output_rejects_invalid_text_and_names_but_accepts_string_data() {
        for invalid in [
            CodeNode::Literal("line\nbreak".to_string()),
            CodeNode::InlineLiteral("nul\0byte".to_string()),
            CodeNode::NameRef(" \t".to_string()),
        ] {
            assert!(matches!(
                validate(&block(vec![invalid]))
                    .unwrap_err()
                    .source_preparation(),
                Some(SourcePreparationError::InvalidTypeNameLowering { .. })
            ));
        }

        assert!(
            validate(&block(vec![CodeNode::StringLit(
                "line\n\0value".to_string()
            )]))
            .is_ok()
        );
    }

    #[test]
    fn lowered_output_rejects_invalid_layout_trailing_separator() {
        use crate::code_node::{LayoutBlock, LayoutBreakMode, TrailingCommaPolicy};

        for separator in [";\n", ";\r", ";\0"] {
            let layout = LayoutBlock::consistent(
                LayoutBreakMode::Space,
                "{ ",
                " }",
                "{",
                "}",
                vec![CodeNode::Literal("status: 201".to_string())],
            )
            .with_trailing_separator(TrailingCommaPolicy::IfBroken, separator);
            let error = validate(&block(vec![CodeNode::Layout(layout)])).unwrap_err();
            assert!(
                matches!(
                    error.source_preparation(),
                    Some(SourcePreparationError::InvalidTypeNameLowering { reason, .. })
                        if reason.contains("layout text contains a line break")
                ),
                "{error}"
            );
        }
    }
}
