use super::{CodeBlock, structure_violation};
use crate::code_node::CodeNode;
use crate::error::{SigilStitchError, SourcePreparationError, StructureViolation};
use crate::type_name_lowering::DiagnosticPath;
use crate::type_name_lowering::validation::validate_type_name;

impl CodeBlock {
    pub(crate) fn rewrite_source(
        &self,
        path: &DiagnosticPath,
        rewrite: impl FnOnce(&mut Vec<CodeNode>) -> Result<(), SigilStitchError>,
    ) -> Result<Self, SigilStitchError> {
        let mut rewritten = self.clone();
        rewrite(&mut rewritten.nodes)?;
        // Indentation may span node vectors, so only the complete rewritten
        // source tree can be checked; validating each callback would reject it.
        if let Some(violation) = structure_violation(&rewritten.nodes) {
            return Err(SourcePreparationError::InvalidRewrittenSource {
                context: path.to_string(),
                violation,
            }
            .into());
        }
        validate_source_nodes(&rewritten.nodes, path)?;
        Ok(rewritten)
    }
}

fn validate_source_nodes(
    nodes: &[CodeNode],
    path: &DiagnosticPath,
) -> Result<(), SigilStitchError> {
    for (index, node) in nodes.iter().enumerate() {
        let node_path = path.node(index);
        match node {
            CodeNode::TypeRef(type_name) => validate_type_name(type_name, &node_path)?,
            CodeNode::Nested(block) => validate_source_nodes(&block.nodes, &path.nested(index))?,
            CodeNode::Layout(layout) => {
                if !layout.has_valid_edge_structure() {
                    return Err(SourcePreparationError::InvalidRewrittenSource {
                        context: node_path.to_string(),
                        violation: StructureViolation::MalformedLayoutEdges,
                    }
                    .into());
                }
                validate_source_nodes(layout.nodes(), &path.nested(index))?
            }
            CodeNode::Sequence(children) => validate_source_nodes(children, &path.sequence(index))?,
            _ => {}
        }
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::lang::rewrite::walk_nodes_mut;
    use crate::lang::typescript::TypeScript;
    use crate::type_name::TypeName;
    use std::cell::Cell;

    fn positions(node: CodeNode) -> [(CodeBlock, &'static str); 3] {
        [
            (
                CodeBlock {
                    nodes: vec![node.clone()],
                },
                "source.node[0]",
            ),
            (
                CodeBlock {
                    nodes: vec![CodeNode::Nested(CodeBlock {
                        nodes: vec![node.clone()],
                    })],
                },
                "source.nested[0].node[0]",
            ),
            (
                CodeBlock {
                    nodes: vec![CodeNode::Sequence(vec![node])],
                },
                "source.sequence[0].node[0]",
            ),
        ]
    }

    #[test]
    fn rewrite_calls_the_hook_once_and_preserves_the_source() {
        let source = CodeBlock {
            nodes: vec![
                CodeNode::Literal("root".to_string()),
                CodeNode::Nested(CodeBlock::of("nested", ()).unwrap()),
                CodeNode::Sequence(vec![CodeNode::Literal("sequence".to_string())]),
            ],
        };
        let hook_calls = Cell::new(0);
        let visits = Cell::new(0);
        let rewritten = source
            .rewrite_source(&DiagnosticPath::root("source"), |nodes| {
                hook_calls.set(hook_calls.get() + 1);
                walk_nodes_mut(nodes, &|nodes| {
                    visits.set(visits.get() + 1);
                    for node in nodes {
                        if let CodeNode::Literal(text) = node {
                            text.push('!');
                        }
                    }
                });
                Ok(())
            })
            .unwrap();

        assert_eq!(hook_calls.get(), 1);
        assert_eq!(visits.get(), 3);
        assert_eq!(
            rewritten.render_standalone(&TypeScript::new(), 80).unwrap(),
            "root!nested!sequence!"
        );
        assert_eq!(
            source.render_standalone(&TypeScript::new(), 80).unwrap(),
            "rootnestedsequence"
        );
    }

    #[test]
    fn rewrite_validates_only_after_the_complete_traversal() {
        let source = CodeBlock::of("%L", CodeBlock::of("value", ()).unwrap()).unwrap();
        let rewritten = source
            .rewrite_source(&DiagnosticPath::root("source"), |nodes| {
                walk_nodes_mut(nodes, &|nodes| {
                    if matches!(nodes.first(), Some(CodeNode::Nested(_))) {
                        nodes.insert(0, CodeNode::Indent);
                    } else {
                        nodes.push(CodeNode::Dedent);
                    }
                });
                Ok(())
            })
            .unwrap();

        assert_eq!(
            rewritten.render_standalone(&TypeScript::new(), 80).unwrap(),
            "  value"
        );
    }

    #[test]
    fn rewrite_can_repair_an_unchecked_source_before_validation() {
        let source = CodeBlock {
            nodes: vec![CodeNode::Dedent],
        };
        let rewritten = source
            .rewrite_source(&DiagnosticPath::root("source"), |nodes| {
                *nodes = vec![CodeNode::Literal("repaired".to_string())];
                Ok(())
            })
            .unwrap();

        assert_eq!(
            rewritten.render_standalone(&TypeScript::new(), 80).unwrap(),
            "repaired"
        );
        assert!(matches!(source.nodes.as_slice(), [CodeNode::Dedent]));
    }

    #[test]
    fn rewrite_rejects_invalid_structure_at_every_position_without_mutating_the_source() {
        let source = CodeBlock::of("original", ()).unwrap();
        for (node, expected_violation) in [
            (
                CodeNode::Dedent,
                StructureViolation::UnbalancedIndent { depth: -1 },
            ),
            (
                CodeNode::Indent,
                StructureViolation::UnbalancedIndent { depth: 1 },
            ),
            (
                CodeNode::InlineLiteral("%>".to_string()),
                StructureViolation::UnresolvedIndentMarker {
                    marker: "%>".to_string(),
                    context: "%L literal".to_string(),
                },
            ),
        ] {
            for (invalid, _) in positions(node) {
                let error = source
                    .rewrite_source(&DiagnosticPath::root("source"), |nodes| {
                        *nodes = invalid.nodes;
                        Ok(())
                    })
                    .unwrap_err();
                assert_eq!(
                    error.source_preparation(),
                    Some(&SourcePreparationError::InvalidRewrittenSource {
                        context: "source".to_owned(),
                        violation: expected_violation.clone(),
                    })
                );
                assert_eq!(
                    source.render_standalone(&TypeScript::new(), 80).unwrap(),
                    "original"
                );
            }
        }
    }

    #[test]
    fn rewrite_rejects_malformed_layout_edge_scopes() {
        let child = CodeBlock::of("first%Wsecond", ()).unwrap();
        let source = CodeBlock::of(
            "%L",
            child.__sigil_coupled_layout(")", crate::code_node::TrailingCommaPolicy::Never, false),
        )
        .unwrap();

        let error = source
            .rewrite_source(&DiagnosticPath::root("source"), |nodes| {
                walk_nodes_mut(nodes, &|nodes| {
                    for node in nodes {
                        if let CodeNode::Layout(layout) = node {
                            *layout.nodes_mut() = vec![
                                CodeNode::Dedent,
                                CodeNode::Literal("first".to_owned()),
                                CodeNode::Indent,
                            ];
                        }
                    }
                });
                Ok(())
            })
            .unwrap_err();

        assert_eq!(
            error.source_preparation(),
            Some(&SourcePreparationError::InvalidRewrittenSource {
                context: "source.nested[0].node[0]".to_owned(),
                violation: StructureViolation::MalformedLayoutEdges,
            })
        );
        assert!(
            error
                .to_string()
                .contains("layout continuation edge scope is malformed")
        );
    }

    #[test]
    fn rewritten_type_preconditions_preserve_the_diagnostic_path() {
        let source = CodeBlock::of("original", ()).unwrap();
        for (invalid, expected_path) in positions(CodeNode::TypeRef(TypeName::primitive(" "))) {
            let error = source
                .rewrite_source(&DiagnosticPath::root("source"), |nodes| {
                    *nodes = invalid.nodes;
                    Ok(())
                })
                .unwrap_err();
            assert!(matches!(
                error.source_preparation(),
                Some(SourcePreparationError::InvalidTypeName { context, reason })
                    if context == expected_path && reason == "primitive spelling must not be blank"
            ));
        }
    }

    #[test]
    fn rewrite_callback_error_short_circuits_before_validation_and_preserves_source() {
        let child = CodeBlock::of("first%Wsecond", ()).unwrap();
        let source = CodeBlock::of(
            "%L",
            child.__sigil_coupled_layout(")", crate::code_node::TrailingCommaPolicy::Never, false),
        )
        .unwrap();
        let expected_before = source.render_standalone(&TypeScript::new(), 80).unwrap();

        let error = source
            .rewrite_source(&DiagnosticPath::root("source"), |nodes| {
                // Corrupt a coupled layout edge, push an unresolved indent marker,
                // leave unbalanced indentation, and insert an invalid TypeRef before
                // failing to prove callback errors are returned verbatim rather than
                // masked by any post-rewrite structural or type validation check.
                walk_nodes_mut(nodes, &|slice| {
                    for node in slice {
                        if let CodeNode::Layout(layout) = node {
                            *layout.nodes_mut() = vec![
                                CodeNode::Dedent,
                                CodeNode::Literal("first".to_owned()),
                                CodeNode::Indent,
                            ];
                        }
                    }
                });
                nodes.push(CodeNode::InlineLiteral("%>".to_string()));
                nodes.push(CodeNode::Dedent);
                nodes.push(CodeNode::TypeRef(TypeName::primitive(" ")));
                Err(SourcePreparationError::RewriteRejected {
                    language: "checked-rewrite".to_owned(),
                    reason: "cannot normalize source tree".to_owned(),
                }
                .into())
            })
            .unwrap_err();

        assert!(matches!(
            error.source_preparation(),
            Some(SourcePreparationError::RewriteRejected { language, reason })
                if language == "checked-rewrite" && reason == "cannot normalize source tree"
        ));
        assert_eq!(
            source.render_standalone(&TypeScript::new(), 80).unwrap(),
            expected_before
        );
    }

    #[test]
    fn rewrite_rejects_non_empty_line_suffix_boundary_and_choice_indent_markers() {
        use crate::code_node::{
            CandidateEdgeWrap, ChoiceRecipe, FallbackTemplate, LayoutBlock, LayoutBreakMode,
            LeadingCandidateFit, LeadingCandidateTemplate,
        };

        let boundary = CodeBlock {
            nodes: vec![CodeNode::Layout(LayoutBlock::line_suffix_boundary())],
        };
        for injected in [
            CodeNode::Literal("leak".to_owned()),
            CodeNode::TypeRef(TypeName::primitive("string")),
        ] {
            let err = boundary
                .rewrite_source(&DiagnosticPath::root("source"), |nodes| {
                    walk_nodes_mut(nodes, &|slice| {
                        for node in slice {
                            if let CodeNode::Layout(layout) = node {
                                layout.nodes_mut().push(injected.clone());
                            }
                        }
                    });
                    Ok(())
                })
                .unwrap_err();
            assert_eq!(
                err.source_preparation(),
                Some(&SourcePreparationError::InvalidRewrittenSource {
                    context: "source.node[0]".to_owned(),
                    violation: StructureViolation::MalformedLayoutEdges,
                })
            );
        }

        // Unresolved indent markers in any ChoiceRecipe candidate text field fail closed.
        let cases = [
            ChoiceRecipe::new(
                LayoutBreakMode::Space,
                false,
                vec![LeadingCandidateTemplate {
                    fit: LeadingCandidateFit::Flat,
                    prefix: "%<".to_owned(),
                    suffix: String::new(),
                    edge_wrap: CandidateEdgeWrap::None,
                    trailing_separator: None,
                }],
                FallbackTemplate {
                    prefix: String::new(),
                    suffix: String::new(),
                    edge_wrap: CandidateEdgeWrap::None,
                    trailing_separator: None,
                },
            ),
            ChoiceRecipe::new(
                LayoutBreakMode::Space,
                false,
                vec![LeadingCandidateTemplate {
                    fit: LeadingCandidateFit::Flat,
                    prefix: String::new(),
                    suffix: "%>".to_owned(),
                    edge_wrap: CandidateEdgeWrap::None,
                    trailing_separator: None,
                }],
                FallbackTemplate {
                    prefix: String::new(),
                    suffix: String::new(),
                    edge_wrap: CandidateEdgeWrap::None,
                    trailing_separator: None,
                },
            ),
            ChoiceRecipe::new(
                LayoutBreakMode::Space,
                false,
                vec![LeadingCandidateTemplate {
                    fit: LeadingCandidateFit::Flat,
                    prefix: String::new(),
                    suffix: String::new(),
                    edge_wrap: CandidateEdgeWrap::None,
                    trailing_separator: Some("%<".to_owned()),
                }],
                FallbackTemplate {
                    prefix: String::new(),
                    suffix: String::new(),
                    edge_wrap: CandidateEdgeWrap::None,
                    trailing_separator: None,
                },
            ),
            ChoiceRecipe::new(
                LayoutBreakMode::Space,
                false,
                vec![LeadingCandidateTemplate {
                    fit: LeadingCandidateFit::Flat,
                    prefix: String::new(),
                    suffix: String::new(),
                    edge_wrap: CandidateEdgeWrap::None,
                    trailing_separator: None,
                }],
                FallbackTemplate {
                    prefix: String::new(),
                    suffix: "%<".to_owned(),
                    edge_wrap: CandidateEdgeWrap::None,
                    trailing_separator: None,
                },
            ),
            ChoiceRecipe::new(
                LayoutBreakMode::Space,
                false,
                vec![LeadingCandidateTemplate {
                    fit: LeadingCandidateFit::Flat,
                    prefix: String::new(),
                    suffix: String::new(),
                    edge_wrap: CandidateEdgeWrap::None,
                    trailing_separator: None,
                }],
                FallbackTemplate {
                    prefix: String::new(),
                    suffix: String::new(),
                    edge_wrap: CandidateEdgeWrap::None,
                    trailing_separator: Some("%>".to_owned()),
                },
            ),
        ];
        let base = CodeBlock::of("ok", ()).unwrap();
        for recipe in cases {
            let err = base
                .rewrite_source(&DiagnosticPath::root("source"), |nodes| {
                    *nodes = vec![CodeNode::Layout(LayoutBlock::choice(
                        recipe.clone(),
                        vec![CodeNode::Literal("x".to_owned())],
                    ))];
                    Ok(())
                })
                .unwrap_err();
            assert!(matches!(
                err.source_preparation(),
                Some(SourcePreparationError::InvalidRewrittenSource {
                    violation: StructureViolation::UnresolvedIndentMarker { .. },
                    ..
                })
            ));
        }
    }
}
