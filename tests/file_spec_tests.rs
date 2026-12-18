use std::cell::RefCell;
use std::rc::Rc;

use sigil_stitch::code_block::CodeBlock;
use sigil_stitch::code_node::{BlockIntent, CodeNode};
use sigil_stitch::error::SigilStitchError;
use sigil_stitch::import::{
    ImportAliasAssignment, ImportAliasConflictResolver, ImportAliasConflicts, ImportAliasRejection,
    ImportEntry, ImportGroup,
};
use sigil_stitch::lang::{CodeLang, RendererLang};
use sigil_stitch::spec::emittable::Emittable;
use sigil_stitch::spec::file_spec::FileSpec;
use sigil_stitch::spec::fun_spec::FunSpec;
use sigil_stitch::spec::modifiers::TypeKind;
use sigil_stitch::spec::type_spec::TypeSpec;
#[allow(
    deprecated,
    reason = "exercise released generic and callable compatibility inputs"
)]
use sigil_stitch::spec::where_spec::TypeParamSpec;
use sigil_stitch::type_name::TypeName;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum SpecOrigin {
    Trace,
    Failure,
    SingleBlock,
    MultipleBlocks,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum ImportRewrite {
    Preserve,
    Remove,
    Replace,
    Introduce,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum SourcePosition {
    Root,
    Nested,
    Sequence,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum SourceLocation {
    Unlabelled,
    ImportRewrite {
        rewrite: ImportRewrite,
        position: SourcePosition,
    },
    Header,
    StoredCode,
    MaterializedSingle,
    MaterializedMultiple(usize),
}

const SOURCE_MARKERS: &[(SourceLocation, &str)] = &[
    (
        SourceLocation::ImportRewrite {
            rewrite: ImportRewrite::Preserve,
            position: SourcePosition::Root,
        },
        "__source_root_preserve__",
    ),
    (
        SourceLocation::ImportRewrite {
            rewrite: ImportRewrite::Remove,
            position: SourcePosition::Root,
        },
        "__source_root_remove__",
    ),
    (
        SourceLocation::ImportRewrite {
            rewrite: ImportRewrite::Replace,
            position: SourcePosition::Root,
        },
        "__source_root_replace__",
    ),
    (
        SourceLocation::ImportRewrite {
            rewrite: ImportRewrite::Introduce,
            position: SourcePosition::Root,
        },
        "__source_root_introduce__",
    ),
    (
        SourceLocation::ImportRewrite {
            rewrite: ImportRewrite::Preserve,
            position: SourcePosition::Nested,
        },
        "__source_nested_preserve__",
    ),
    (
        SourceLocation::ImportRewrite {
            rewrite: ImportRewrite::Remove,
            position: SourcePosition::Nested,
        },
        "__source_nested_remove__",
    ),
    (
        SourceLocation::ImportRewrite {
            rewrite: ImportRewrite::Replace,
            position: SourcePosition::Nested,
        },
        "__source_nested_replace__",
    ),
    (
        SourceLocation::ImportRewrite {
            rewrite: ImportRewrite::Introduce,
            position: SourcePosition::Nested,
        },
        "__source_nested_introduce__",
    ),
    (
        SourceLocation::ImportRewrite {
            rewrite: ImportRewrite::Preserve,
            position: SourcePosition::Sequence,
        },
        "__source_sequence_preserve__",
    ),
    (
        SourceLocation::ImportRewrite {
            rewrite: ImportRewrite::Remove,
            position: SourcePosition::Sequence,
        },
        "__source_sequence_remove__",
    ),
    (
        SourceLocation::ImportRewrite {
            rewrite: ImportRewrite::Replace,
            position: SourcePosition::Sequence,
        },
        "__source_sequence_replace__",
    ),
    (
        SourceLocation::ImportRewrite {
            rewrite: ImportRewrite::Introduce,
            position: SourcePosition::Sequence,
        },
        "__source_sequence_introduce__",
    ),
    (SourceLocation::Header, "__source_header__"),
    (SourceLocation::StoredCode, "__source_stored_code__"),
    (
        SourceLocation::MaterializedSingle,
        "__source_materialized_single__",
    ),
    (
        SourceLocation::MaterializedMultiple(0),
        "__source_materialized_multiple_0__",
    ),
    (
        SourceLocation::MaterializedMultiple(1),
        "__source_materialized_multiple_1__",
    ),
];

impl SourceLocation {
    fn marker(self) -> &'static str {
        if self == Self::Unlabelled {
            return "";
        }

        SOURCE_MARKERS
            .iter()
            .find_map(|(location, marker)| (*location == self).then_some(*marker))
            .unwrap_or_else(|| panic!("no source marker registered for {self:?}"))
    }

    fn from_marker(marker: &str) -> Option<Self> {
        SOURCE_MARKERS
            .iter()
            .find_map(|(location, candidate)| (*candidate == marker).then_some(*location))
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
enum PipelineEvent {
    Validate(SpecOrigin),
    Emit(SpecOrigin),
    Rewrite(SourceLocation),
    Lower(TypeName),
    RenderStatement,
    RenderOpen,
    RenderTransition,
    RenderClose,
}

#[derive(Debug, Clone)]
struct PipelineLang {
    events: Rc<RefCell<Vec<PipelineEvent>>>,
}

impl PipelineLang {
    fn new(events: Rc<RefCell<Vec<PipelineEvent>>>) -> Self {
        Self { events }
    }
}

fn take_source_location(nodes: &mut Vec<CodeNode>) -> Option<SourceLocation> {
    let mut index = 0;
    while index < nodes.len() {
        let location = match &mut nodes[index] {
            CodeNode::Literal(text) => SourceLocation::from_marker(text),
            CodeNode::Nested(block) => take_source_location(block.nodes_mut()),
            CodeNode::Sequence(children) => take_source_location(children),
            _ => None,
        };
        if let Some(location) = location {
            if matches!(&nodes[index], CodeNode::Literal(text) if SourceLocation::from_marker(text).is_some())
            {
                nodes.remove(index);
            }
            return Some(location);
        }
        index += 1;
    }
    None
}

fn rewrite_pipeline_nodes(nodes: &mut Vec<CodeNode>) {
    let mut index = 0;
    while index < nodes.len() {
        if matches!(
            &nodes[index],
            CodeNode::TypeRef(TypeName::Importable { name, .. }) if name == "Removed"
        ) {
            nodes.remove(index);
            continue;
        }

        if matches!(
            &nodes[index],
            CodeNode::TypeRef(TypeName::Importable { name, .. }) if name == "BeforeReplace"
        ) {
            nodes[index] =
                CodeNode::TypeRef(TypeName::importable_type("./replacement", "Replaced"));
        } else if matches!(&nodes[index], CodeNode::Literal(text) if text == "INSERT_IMPORT") {
            nodes[index] = CodeNode::TypeRef(TypeName::importable_type("./rewritten", "User"));
        } else if matches!(&nodes[index], CodeNode::Literal(text) if text == "INVALID_REWRITE") {
            nodes[index] = CodeNode::Dedent;
        } else {
            match &mut nodes[index] {
                CodeNode::Nested(block) => rewrite_pipeline_nodes(block.nodes_mut()),
                CodeNode::Sequence(children) => rewrite_pipeline_nodes(children),
                _ => {}
            }
        }
        index += 1;
    }
}

impl RendererLang for PipelineLang {
    fn file_extension(&self) -> &str {
        "pipeline"
    }

    fn line_comment_prefix(&self) -> &str {
        "//"
    }

    fn try_rewrite_nodes(&self, nodes: &mut Vec<CodeNode>) -> Result<(), SigilStitchError> {
        let location = take_source_location(nodes).unwrap_or(SourceLocation::Unlabelled);
        self.events
            .borrow_mut()
            .push(PipelineEvent::Rewrite(location));
        rewrite_pipeline_nodes(nodes);
        Ok(())
    }

    #[allow(
        deprecated,
        reason = "exercise released generic and callable compatibility inputs"
    )]
    fn lower_type_name(&self, type_name: &TypeName) -> Result<CodeBlock, SigilStitchError> {
        self.events
            .borrow_mut()
            .push(PipelineEvent::Lower(type_name.clone()));
        if matches!(type_name, TypeName::Primitive(name) if name == "unsupported") {
            return Err(SigilStitchError::UnsupportedTypeName {
                language: self.file_extension().to_string(),
                context: String::new(),
                reason: "intentional target rejection".to_string(),
            });
        }
        if matches!(type_name, TypeName::Primitive(name) if name == "invalid-lowering") {
            return CodeBlock::of("%]", ());
        }
        let terminal = match type_name {
            TypeName::Primitive(name) if name == "MetadataDerived" => {
                TypeName::importable_type("./metadata-derived", "MetadataDerived")
            }
            TypeName::Generic { base, .. } if matches!(base.as_ref(), TypeName::Primitive(name) if name == "MetadataCompound") => {
                TypeName::importable_type("./metadata-compound", "MetadataCompound")
            }
            TypeName::Importable {
                module,
                name,
                is_type_only,
                alias,
                ..
            } => TypeName::Importable {
                module: module.clone(),
                name: name.clone(),
                is_type_only: *is_type_only,
                alias: alias.clone(),
                qualified: false,
            },
            TypeName::Primitive(name) | TypeName::Raw(name) => TypeName::primitive(name),
            _ => TypeName::primitive("LoweredType"),
        };
        CodeBlock::of("%T", (terminal,))
    }

    fn render_statement_end(&self) -> Result<&str, SigilStitchError> {
        self.events
            .borrow_mut()
            .push(PipelineEvent::RenderStatement);
        Ok(";")
    }

    fn render_block_open(
        &self,
        _intent: BlockIntent,
        _condition: &str,
    ) -> Result<&str, SigilStitchError> {
        self.events.borrow_mut().push(PipelineEvent::RenderOpen);
        Ok("{")
    }

    fn render_block_close(
        &self,
        _intent: BlockIntent,
        _condition: &str,
    ) -> Result<&str, SigilStitchError> {
        self.events.borrow_mut().push(PipelineEvent::RenderClose);
        Ok("}")
    }

    fn render_branch_transition(
        &self,
        _intent: BlockIntent,
        _condition: &str,
    ) -> Result<String, SigilStitchError> {
        self.events
            .borrow_mut()
            .push(PipelineEvent::RenderTransition);
        Ok("} ".to_string())
    }
}

impl CodeLang for PipelineLang {
    fn render_imports(&self, imports: &ImportGroup) -> String {
        imports
            .entries()
            .iter()
            .filter(|entry| !entry.is_side_effect && !entry.is_wildcard)
            .map(|entry| {
                format!(
                    "import {} as {} from {}",
                    entry.name,
                    entry.resolved_name(),
                    entry.module
                )
            })
            .collect::<Vec<_>>()
            .join("\n")
    }
}

#[derive(Debug, Clone, Copy)]
enum PipelineSpecFailure {
    None,
    Validation,
    Emission,
}

#[derive(Debug)]
struct PipelineSpec {
    events: Rc<RefCell<Vec<PipelineEvent>>>,
    origin: SpecOrigin,
    blocks: Vec<CodeBlock>,
    failure: PipelineSpecFailure,
}

impl PipelineSpec {
    fn one_block(
        events: Rc<RefCell<Vec<PipelineEvent>>>,
        origin: SpecOrigin,
        block: CodeBlock,
        failure: PipelineSpecFailure,
    ) -> Self {
        Self {
            events,
            origin,
            blocks: vec![block],
            failure,
        }
    }

    fn multiple_blocks(
        events: Rc<RefCell<Vec<PipelineEvent>>>,
        origin: SpecOrigin,
        blocks: Vec<CodeBlock>,
    ) -> Self {
        Self {
            events,
            origin,
            blocks,
            failure: PipelineSpecFailure::None,
        }
    }
}

impl Emittable for PipelineSpec {
    fn collect_validation_errors(&self, _lang: &dyn CodeLang, errors: &mut Vec<SigilStitchError>) {
        self.events
            .borrow_mut()
            .push(PipelineEvent::Validate(self.origin));
        if matches!(self.failure, PipelineSpecFailure::Validation) {
            errors.push(SigilStitchError::Render {
                context: "PipelineSpec::validate".to_string(),
                message: "intentional validation failure".to_string(),
            });
        }
    }

    fn emit_members(&self, _lang: &dyn CodeLang) -> Result<Vec<CodeBlock>, SigilStitchError> {
        self.events
            .borrow_mut()
            .push(PipelineEvent::Emit(self.origin));
        if matches!(self.failure, PipelineSpecFailure::Emission) {
            return Err(SigilStitchError::Render {
                context: "PipelineSpec::emit_members".to_string(),
                message: "intentional emission failure".to_string(),
            });
        }
        Ok(self.blocks.clone())
    }
}

fn control_flow_with_type(type_name: TypeName) -> CodeBlock {
    let mut block = CodeBlock::builder();
    block.begin_control_flow("if ready", ());
    block.add_statement("value: %T", (type_name,));
    block.next_control_flow("else", ());
    block.add_statement("fallback", ());
    block.end_control_flow();
    block.build().unwrap()
}

fn located_source_node(location: SourceLocation, node: CodeNode) -> CodeBlock {
    let mut block = CodeBlock::of(location.marker(), ()).unwrap();
    block.nodes_mut().push(node);
    block
}

fn located_type(location: SourceLocation, type_name: TypeName) -> CodeBlock {
    located_source_node(location, CodeNode::TypeRef(type_name))
}

fn rewrite_operand(rewrite: ImportRewrite) -> CodeNode {
    match rewrite {
        ImportRewrite::Preserve => {
            CodeNode::TypeRef(TypeName::importable_type("./preserved", "Preserved"))
        }
        ImportRewrite::Remove => {
            CodeNode::TypeRef(TypeName::importable_type("./removed", "Removed"))
        }
        ImportRewrite::Replace => CodeNode::TypeRef(TypeName::importable_type(
            "./before-replace",
            "BeforeReplace",
        )),
        ImportRewrite::Introduce => CodeNode::Literal("INSERT_IMPORT".to_string()),
    }
}

fn expected_rewritten_type(rewrite: ImportRewrite) -> Option<TypeName> {
    match rewrite {
        ImportRewrite::Preserve => Some(TypeName::importable_type("./preserved", "Preserved")),
        ImportRewrite::Remove => None,
        ImportRewrite::Replace => Some(TypeName::importable_type("./replacement", "Replaced")),
        ImportRewrite::Introduce => Some(TypeName::importable_type("./rewritten", "User")),
    }
}

fn positioned_rewrite_block(rewrite: ImportRewrite, position: SourcePosition) -> CodeBlock {
    let location = SourceLocation::ImportRewrite { rewrite, position };
    let mut located = located_source_node(location, rewrite_operand(rewrite));

    match position {
        SourcePosition::Root => located,
        SourcePosition::Nested => CodeBlock::of("%L", (located,)).unwrap(),
        SourcePosition::Sequence => {
            let children = std::mem::take(located.nodes_mut());
            let mut root = CodeBlock::of("", ()).unwrap();
            root.nodes_mut().push(CodeNode::Sequence(children));
            root
        }
    }
}

struct ModuleResolver;

impl ImportAliasConflictResolver for ModuleResolver {
    fn resolve(
        &self,
        conflicts: &ImportAliasConflicts<'_>,
    ) -> Result<Vec<ImportAliasAssignment>, ImportAliasRejection> {
        Ok(conflicts
            .conflicts()
            .iter()
            .flat_map(|conflict| conflict.claims())
            .map(|claim| {
                let local_name = if claim.module() == "./models" {
                    "PrimaryUser"
                } else {
                    "SecondaryUser"
                };
                ImportAliasAssignment::new(claim.id(), local_name)
            })
            .collect())
    }
}

struct RejectingResolver;

impl ImportAliasConflictResolver for RejectingResolver {
    fn resolve(
        &self,
        _conflicts: &ImportAliasConflicts<'_>,
    ) -> Result<Vec<ImportAliasAssignment>, ImportAliasRejection> {
        Err(ImportAliasRejection::new("aliases disabled by caller"))
    }
}

#[test]
fn test_empty_file() {
    let file = FileSpec::builder("empty.ts").build().unwrap();
    let output = file.render(80).unwrap();
    assert!(output.is_empty() || output.trim().is_empty());
}

#[test]
fn test_simple_file_with_import() {
    let user = TypeName::importable_type("./models", "User");

    let mut b = CodeBlock::builder();
    b.add_statement("const u: %T = getUser()", (user,));
    let block = b.build().unwrap();

    let file = FileSpec::builder("user.ts")
        .add_code(block)
        .build()
        .unwrap();

    let output = file.render(80).unwrap();
    assert!(output.contains("import type { User } from './models'"));
    assert!(output.contains("const u: User = getUser();"));
}

#[test]
fn file_validation_and_render_record_the_complete_pipeline_trace() {
    let events = Rc::new(RefCell::new(Vec::new()));
    let type_name = TypeName::importable_type("./models", "User");
    let file = FileSpec::builder_with("trace.pipeline", PipelineLang::new(events.clone()))
        .add_spec(PipelineSpec::one_block(
            events.clone(),
            SpecOrigin::Trace,
            control_flow_with_type(type_name.clone()),
            PipelineSpecFailure::None,
        ))
        .build()
        .unwrap();

    file.validate().unwrap();
    assert_eq!(
        events.borrow().as_slice(),
        &[PipelineEvent::Validate(SpecOrigin::Trace)]
    );
    events.borrow_mut().clear();

    let output = file.render(80).unwrap();

    assert!(output.contains("import User as User from ./models"));
    assert!(output.contains("value: User"));
    assert_eq!(
        events.borrow().as_slice(),
        &[
            PipelineEvent::Validate(SpecOrigin::Trace),
            PipelineEvent::Emit(SpecOrigin::Trace),
            PipelineEvent::Rewrite(SourceLocation::Unlabelled),
            PipelineEvent::Lower(type_name),
            PipelineEvent::RenderOpen,
            PipelineEvent::RenderStatement,
            PipelineEvent::RenderTransition,
            PipelineEvent::RenderOpen,
            PipelineEvent::RenderStatement,
            PipelineEvent::RenderClose,
        ]
    );
}

#[test]
fn standalone_render_records_rewrite_lowering_and_terminal_renderer_events_once() {
    let events = Rc::new(RefCell::new(Vec::new()));
    let type_name = TypeName::primitive("Value");
    let block = control_flow_with_type(type_name.clone());

    let output = block
        .render_standalone(&PipelineLang::new(events.clone()), 80)
        .unwrap();

    assert!(output.contains("value: Value"));
    assert_eq!(
        events.borrow().as_slice(),
        &[
            PipelineEvent::Rewrite(SourceLocation::Unlabelled),
            PipelineEvent::Lower(type_name),
            PipelineEvent::RenderOpen,
            PipelineEvent::RenderStatement,
            PipelineEvent::RenderTransition,
            PipelineEvent::RenderOpen,
            PipelineEvent::RenderStatement,
            PipelineEvent::RenderClose,
        ]
    );
}

#[test]
fn pipeline_failures_stop_before_every_later_event() {
    let cases = [
        (
            PipelineSpecFailure::Validation,
            CodeBlock::of("unreached", ()).unwrap(),
            vec![PipelineEvent::Validate(SpecOrigin::Failure)],
            "intentional validation failure",
        ),
        (
            PipelineSpecFailure::Emission,
            CodeBlock::of("unreached", ()).unwrap(),
            vec![
                PipelineEvent::Validate(SpecOrigin::Failure),
                PipelineEvent::Emit(SpecOrigin::Failure),
            ],
            "intentional emission failure",
        ),
        (
            PipelineSpecFailure::None,
            CodeBlock::of("INVALID_REWRITE", ()).unwrap(),
            vec![
                PipelineEvent::Validate(SpecOrigin::Failure),
                PipelineEvent::Emit(SpecOrigin::Failure),
                PipelineEvent::Rewrite(SourceLocation::Unlabelled),
            ],
            "rewritten source",
        ),
        (
            PipelineSpecFailure::None,
            CodeBlock::of("%T", (TypeName::primitive(" "),)).unwrap(),
            vec![
                PipelineEvent::Validate(SpecOrigin::Failure),
                PipelineEvent::Emit(SpecOrigin::Failure),
                PipelineEvent::Rewrite(SourceLocation::Unlabelled),
            ],
            "primitive spelling must not be blank",
        ),
        (
            PipelineSpecFailure::None,
            CodeBlock::of("%T", (TypeName::primitive("unsupported"),)).unwrap(),
            vec![
                PipelineEvent::Validate(SpecOrigin::Failure),
                PipelineEvent::Emit(SpecOrigin::Failure),
                PipelineEvent::Rewrite(SourceLocation::Unlabelled),
                PipelineEvent::Lower(TypeName::primitive("unsupported")),
            ],
            "intentional target rejection",
        ),
        (
            PipelineSpecFailure::None,
            CodeBlock::of("%T", (TypeName::primitive("invalid-lowering"),)).unwrap(),
            vec![
                PipelineEvent::Validate(SpecOrigin::Failure),
                PipelineEvent::Emit(SpecOrigin::Failure),
                PipelineEvent::Rewrite(SourceLocation::Unlabelled),
                PipelineEvent::Lower(TypeName::primitive("invalid-lowering")),
            ],
            "not valid inside one type expression",
        ),
    ];

    for (failure, block, expected_events, expected_error) in cases {
        let events = Rc::new(RefCell::new(Vec::new()));
        let file = FileSpec::builder_with("failure.pipeline", PipelineLang::new(events.clone()))
            .add_spec(PipelineSpec::one_block(
                events.clone(),
                SpecOrigin::Failure,
                block,
                failure,
            ))
            .build()
            .unwrap();

        let error = file.render(80).unwrap_err();

        assert!(
            error.to_string().contains(expected_error),
            "expected {expected_error:?}, got {error}"
        );
        assert_eq!(events.borrow().as_slice(), expected_events);
    }
}

#[test]
fn test_conflicting_imports() {
    let user1 = TypeName::importable_type("./models", "User");
    let user2 = TypeName::importable_type("./other", "User");

    let mut b = CodeBlock::builder();
    b.add_statement("const u1: %T = get1()", (user1,));
    b.add_statement("const u2: %T = get2()", (user2,));
    let block = b.build().unwrap();

    let file = FileSpec::builder("user.ts")
        .add_code(block)
        .build()
        .unwrap();

    let output = file.render(80).unwrap();
    assert!(output.contains("const u1: User = get1();"));
    assert!(output.contains("const u2: OtherUser = get2();"));
    assert!(output.contains("User as OtherUser"));
}

#[test]
fn rewrite_effects_apply_at_every_structural_position_before_lowering_and_imports() {
    use ImportRewrite::{Introduce, Preserve, Remove, Replace};
    use SourcePosition::{Nested, Root, Sequence};

    for rewrite in [Preserve, Remove, Replace, Introduce] {
        for position in [Root, Nested, Sequence] {
            let events = Rc::new(RefCell::new(Vec::new()));
            let location = SourceLocation::ImportRewrite { rewrite, position };
            let file = FileSpec::builder_with(
                "rewrite-matrix.pipeline",
                PipelineLang::new(events.clone()),
            )
            .add_code(positioned_rewrite_block(rewrite, position))
            .build()
            .unwrap();

            let output = file.render(80).unwrap();
            let expected_type = expected_rewritten_type(rewrite);
            let mut expected_events = vec![PipelineEvent::Rewrite(location)];
            if let Some(type_name) = &expected_type {
                expected_events.push(PipelineEvent::Lower(type_name.clone()));
            }

            assert_eq!(
                events.borrow().as_slice(),
                expected_events,
                "rewrite={rewrite:?}, position={position:?}"
            );

            let import_lines: Vec<_> = output
                .lines()
                .filter(|line| line.starts_with("import "))
                .collect();
            let expected_imports = match rewrite {
                Preserve => vec!["import Preserved as Preserved from ./preserved"],
                Remove => Vec::new(),
                Replace => vec!["import Replaced as Replaced from ./replacement"],
                Introduce => vec!["import User as User from ./rewritten"],
            };
            assert_eq!(
                import_lines, expected_imports,
                "rewrite={rewrite:?}, position={position:?}"
            );

            match expected_type {
                Some(TypeName::Importable { name, .. }) => assert!(
                    output.lines().any(|line| line == name),
                    "rewritten type was not rendered for rewrite={rewrite:?}, position={position:?}: {output:?}"
                ),
                None => assert!(
                    !output.contains("Removed") && !output.contains("./removed"),
                    "removed type survived for position={position:?}: {output:?}"
                ),
                Some(other) => panic!("unexpected rewrite expectation: {other:?}"),
            }
        }
    }
}

#[test]
fn source_block_owners_are_rewritten_and_lowered_in_dispatch_order() {
    let events = Rc::new(RefCell::new(Vec::new()));
    let header_type = TypeName::importable_type("./header", "HeaderType");
    let stored_type = TypeName::importable_type("./stored", "StoredType");
    let single_type = TypeName::importable_type("./single", "SingleType");
    let multiple_zero_type = TypeName::importable_type("./multiple-zero", "MultipleZeroType");
    let multiple_one_type = TypeName::importable_type("./multiple-one", "MultipleOneType");

    let file = FileSpec::builder_with("owners.pipeline", PipelineLang::new(events.clone()))
        .header(located_type(SourceLocation::Header, header_type.clone()))
        .add_code(located_type(
            SourceLocation::StoredCode,
            stored_type.clone(),
        ))
        .add_spec(PipelineSpec::one_block(
            events.clone(),
            SpecOrigin::SingleBlock,
            located_type(SourceLocation::MaterializedSingle, single_type.clone()),
            PipelineSpecFailure::None,
        ))
        .add_spec(PipelineSpec::multiple_blocks(
            events.clone(),
            SpecOrigin::MultipleBlocks,
            vec![
                located_type(
                    SourceLocation::MaterializedMultiple(0),
                    multiple_zero_type.clone(),
                ),
                located_type(
                    SourceLocation::MaterializedMultiple(1),
                    multiple_one_type.clone(),
                ),
            ],
        ))
        .build()
        .unwrap();

    let output = file.render(80).unwrap();

    assert_eq!(
        events.borrow().as_slice(),
        &[
            PipelineEvent::Validate(SpecOrigin::SingleBlock),
            PipelineEvent::Validate(SpecOrigin::MultipleBlocks),
            PipelineEvent::Emit(SpecOrigin::SingleBlock),
            PipelineEvent::Emit(SpecOrigin::MultipleBlocks),
            PipelineEvent::Rewrite(SourceLocation::Header),
            PipelineEvent::Lower(header_type),
            PipelineEvent::Rewrite(SourceLocation::StoredCode),
            PipelineEvent::Lower(stored_type),
            PipelineEvent::Rewrite(SourceLocation::MaterializedSingle),
            PipelineEvent::Lower(single_type),
            PipelineEvent::Rewrite(SourceLocation::MaterializedMultiple(0)),
            PipelineEvent::Lower(multiple_zero_type),
            PipelineEvent::Rewrite(SourceLocation::MaterializedMultiple(1)),
            PipelineEvent::Lower(multiple_one_type),
        ]
    );
    assert_eq!(
        output
            .lines()
            .filter(|line| line.starts_with("import "))
            .collect::<Vec<_>>(),
        [
            "import HeaderType as HeaderType from ./header",
            "import StoredType as StoredType from ./stored",
            "import SingleType as SingleType from ./single",
            "import MultipleZeroType as MultipleZeroType from ./multiple-zero",
            "import MultipleOneType as MultipleOneType from ./multiple-one",
        ]
    );
    for rendered_type in [
        "HeaderType",
        "StoredType",
        "SingleType",
        "MultipleZeroType",
        "MultipleOneType",
    ] {
        assert!(
            output.lines().any(|line| line == rendered_type),
            "missing {rendered_type} in {output:?}"
        );
    }
}

#[test]
#[allow(
    deprecated,
    reason = "exercise released generic and callable compatibility inputs"
)]
fn raw_import_metadata_matrix_lowers_without_rewriting_opaque_content() {
    let content = "INSERT_IMPORT __source_header__\r\n";
    let compound = TypeName::generic(
        TypeName::primitive("MetadataCompound"),
        vec![TypeName::primitive("Value")],
    );
    let cases = [
        (TypeName::primitive("MetadataPrimitive"), None),
        (
            TypeName::importable_type("./metadata", "MetadataImport"),
            Some("import MetadataImport as MetadataImport from ./metadata"),
        ),
        (
            compound,
            Some("import MetadataCompound as MetadataCompound from ./metadata-compound"),
        ),
        (
            TypeName::primitive("MetadataDerived"),
            Some("import MetadataDerived as MetadataDerived from ./metadata-derived"),
        ),
    ];

    for (metadata_type, expected_import) in cases {
        let events = Rc::new(RefCell::new(Vec::new()));
        let file = FileSpec::builder_with("raw.pipeline", PipelineLang::new(events.clone()))
            .add_raw_with_imports(content, vec![metadata_type.clone()])
            .build()
            .unwrap();

        let output = file.render(80).unwrap();

        assert!(
            output.ends_with(content),
            "opaque bytes changed for {metadata_type:?}: {output:?}"
        );
        assert_eq!(
            events.borrow().as_slice(),
            &[PipelineEvent::Lower(metadata_type.clone())]
        );
        assert_eq!(
            output
                .lines()
                .filter(|line| line.starts_with("import "))
                .collect::<Vec<_>>(),
            expected_import.into_iter().collect::<Vec<_>>()
        );
    }
}

#[test]
fn invalid_raw_import_metadata_fails_before_lowering_or_rewriting() {
    let events = Rc::new(RefCell::new(Vec::new()));
    let file = FileSpec::builder_with("raw-invalid.pipeline", PipelineLang::new(events.clone()))
        .add_raw_with_imports(
            "INSERT_IMPORT __source_header__\r\n",
            vec![TypeName::primitive(" ")],
        )
        .build()
        .unwrap();

    assert!(matches!(
        file.render(80),
        Err(SigilStitchError::InvalidTypeName { reason, .. })
            if reason == "primitive spelling must not be blank"
    ));
    assert!(events.borrow().is_empty());
}

#[test]
#[allow(
    deprecated,
    reason = "exercise released generic and callable compatibility inputs"
)]
fn repeated_structural_types_are_lowered_once_per_original_root() {
    let events = Rc::new(RefCell::new(Vec::new()));
    let repeated = TypeName::generic(
        TypeName::primitive("Container"),
        vec![TypeName::primitive("Value")],
    );
    let block = CodeBlock::of("%T and %T", (repeated.clone(), repeated.clone())).unwrap();
    let file = FileSpec::builder_with("repeated.pipeline", PipelineLang::new(events.clone()))
        .add_code(block)
        .build()
        .unwrap();

    assert!(
        file.render(80)
            .unwrap()
            .contains("LoweredType and LoweredType")
    );
    assert_eq!(
        events
            .borrow()
            .iter()
            .filter(|event| **event == PipelineEvent::Lower(repeated.clone()))
            .count(),
        2
    );
}

#[test]
fn invalid_type_lowering_output_aborts_before_source_rendering() {
    let events = Rc::new(RefCell::new(Vec::new()));
    let file = FileSpec::builder_with("invalid.pipeline", PipelineLang::new(events.clone()))
        .add_code(
            CodeBlock::of(
                "prefix %T suffix",
                (TypeName::primitive("invalid-lowering"),),
            )
            .unwrap(),
        )
        .build()
        .unwrap();

    assert!(matches!(
        file.render(80),
        Err(SigilStitchError::InvalidTypeNameLowering { reason, .. })
            if reason.contains("not valid inside one type expression")
    ));
    assert_eq!(
        events.borrow().last(),
        Some(&PipelineEvent::Lower(TypeName::primitive(
            "invalid-lowering"
        )))
    );
}

#[test]
fn file_render_uses_custom_alias_assignments_or_returns_only_an_error() {
    let block = CodeBlock::of(
        "%T %T",
        (
            TypeName::importable_type("./models", "User"),
            TypeName::importable_type("./other", "User"),
        ),
    )
    .unwrap();
    let file = FileSpec::builder("custom.ts")
        .add_code(block)
        .build()
        .unwrap();

    let output = file
        .render_with_import_alias_resolver(80, &ModuleResolver)
        .unwrap();
    assert!(output.contains("User as PrimaryUser"));
    assert!(output.contains("User as SecondaryUser"));
    assert!(output.contains("PrimaryUser SecondaryUser"));

    assert!(matches!(
        file.render_with_import_alias_resolver(80, &RejectingResolver),
        Err(SigilStitchError::ImportAliasResolverRejected { reason })
            if reason == "aliases disabled by caller"
    ));
}

#[test]
fn standalone_renderer_uses_the_callers_resolved_imports_without_mutating_them() {
    let imports = ImportGroup::from(vec![ImportEntry {
        module: "./models".to_string(),
        name: "User".to_string(),
        alias: Some("CallerUser".to_string()),
        is_type_only: true,
        is_side_effect: false,
        is_wildcard: false,
    }]);
    let block = CodeBlock::of(
        "value: %T",
        (TypeName::importable_type("./models", "User"),),
    )
    .unwrap();
    let lang = sigil_stitch::lang::typescript::TypeScript::new();
    let renderer = sigil_stitch::code_renderer::CodeRenderer::new(&lang, &imports, 80);

    assert_eq!(renderer.render(&block).unwrap(), "value: CallerUser");
    assert_eq!(imports.entries()[0].alias.as_deref(), Some("CallerUser"));
}

#[test]
fn test_raw_content_no_import_tracking() {
    let file = FileSpec::builder("raw.ts")
        .add_raw("// This is raw content\nexport const VERSION = '1.0.0';\n")
        .build()
        .unwrap();

    let output = file.render(80).unwrap();
    assert!(output.contains("// This is raw content"));
    assert!(output.contains("export const VERSION = '1.0.0';"));
    assert!(!output.contains("import"));
}

#[test]
fn test_mixed_code_and_raw() {
    let user = TypeName::importable_type("./models", "User");

    let mut b = CodeBlock::builder();
    b.add_statement("const u: %T = getUser()", (user,));
    let block = b.build().unwrap();

    let file = FileSpec::builder("mixed.ts")
        .add_raw("// Generated file, do not edit.\n")
        .add_code(block)
        .build()
        .unwrap();

    let output = file.render(80).unwrap();
    assert!(output.contains("import type { User }"));
    assert!(output.contains("// Generated file"));
    assert!(output.contains("const u: User = getUser();"));
}

#[test]
fn test_file_with_header() {
    let mut header_builder = CodeBlock::builder();
    header_builder.add("// License: MIT", ());
    let header = header_builder.build().unwrap();

    let mut b = CodeBlock::builder();
    b.add_statement("const x = 1", ());
    let block = b.build().unwrap();

    let file = FileSpec::builder("test.ts")
        .header(header)
        .add_code(block)
        .build()
        .unwrap();

    let output = file.render(80).unwrap();
    assert!(output.starts_with("// License: MIT"));
    assert!(output.contains("const x = 1;"));
}

#[test]
fn test_dedup_same_import() {
    let user1 = TypeName::importable_type("./models", "User");
    let user2 = TypeName::importable_type("./models", "User");

    let mut b = CodeBlock::builder();
    b.add_statement("const u1: %T = get1()", (user1,));
    b.add_statement("const u2: %T = get2()", (user2,));
    let block = b.build().unwrap();

    let file = FileSpec::builder("user.ts")
        .add_code(block)
        .build()
        .unwrap();

    let output = file.render(80).unwrap();
    let import_count = output.matches("import type { User }").count();
    assert_eq!(import_count, 1);
}

#[test]
fn test_build_empty_filename_errors() {
    let result = FileSpec::builder("").build();
    assert!(result.is_err());
    assert!(
        result
            .unwrap_err()
            .to_string()
            .contains("'name' must not be empty")
    );
}

#[test]
fn test_aliased_type_in_codeblock() {
    let user = TypeName::importable("./models", "User").with_alias("UserModel");

    let mut b = CodeBlock::builder();
    b.add_statement("const u: %T = getUser()", (user,));
    let block = b.build().unwrap();

    let file = FileSpec::builder("user.ts")
        .add_code(block)
        .build()
        .unwrap();

    let output = file.render(80).unwrap();
    assert!(
        output.contains("User as UserModel"),
        "Expected aliased import, got:\n{output}"
    );
    assert!(
        output.contains("const u: UserModel = getUser();"),
        "Expected alias in code, got:\n{output}"
    );
}

#[test]
fn test_aliased_type_with_auto_alias_conflict() {
    let user1 = TypeName::importable_type("./models", "User").with_alias("ModelUser");
    let user2 = TypeName::importable_type("./other", "User");

    let mut b = CodeBlock::builder();
    b.add_statement("const u1: %T = get1()", (user1,));
    b.add_statement("const u2: %T = get2()", (user2,));
    let block = b.build().unwrap();

    let file = FileSpec::builder("user.ts")
        .add_code(block)
        .build()
        .unwrap();

    let output = file.render(80).unwrap();
    assert!(
        output.contains("const u1: ModelUser = get1();"),
        "Expected preferred alias, got:\n{output}"
    );
    assert!(
        output.contains("const u2: OtherUser = get2();"),
        "Expected auto-alias for second, got:\n{output}"
    );
}

#[test]
fn test_serde_round_trip_render_returns_error_without_lang() {
    let file = FileSpec::builder("test.ts")
        .add_code(CodeBlock::of("const x = 1", ()).unwrap())
        .build()
        .unwrap();

    let json = serde_json::to_string(&file).unwrap();
    let deserialized: FileSpec = serde_json::from_str(&json).unwrap();

    let err = deserialized.render(80).unwrap_err();
    assert!(err.to_string().contains("no language"));
}

#[test]
fn test_serde_round_trip_with_lang() {
    use sigil_stitch::lang::typescript::TypeScript;

    let mut b = CodeBlock::builder();
    b.add_statement("const x = 1", ());
    let file = FileSpec::builder("test.ts")
        .add_code(b.build().unwrap())
        .build()
        .unwrap();

    let json = serde_json::to_string(&file).unwrap();
    let deserialized: FileSpec = serde_json::from_str(&json).unwrap();

    let output = deserialized
        .with_lang(TypeScript::new())
        .render(80)
        .unwrap();
    assert!(
        output.contains("const x = 1;"),
        "Expected 'const x = 1;' in output:\n{output}"
    );
}

#[test]
fn test_custom_emittable_via_add_spec() {
    #[derive(Debug)]
    struct CommentSpec(&'static str);

    impl Emittable for CommentSpec {
        fn emit_members(&self, lang: &dyn CodeLang) -> Result<Vec<CodeBlock>, SigilStitchError> {
            let mut cb = CodeBlock::builder();
            let p = lang.line_comment_prefix();
            let s = lang.line_comment_suffix();
            cb.add(&format!("{p} {}{s}", self.0), ());
            Ok(vec![cb.build()?])
        }
    }

    let mut code_cb = CodeBlock::builder();
    code_cb.add_statement("const x = 1", ());

    let file = FileSpec::builder("test.ts")
        .add_code(code_cb.build().unwrap())
        .add_spec(CommentSpec("AUTO-GENERATED"))
        .add_function(
            FunSpec::builder("foo")
                .body(CodeBlock::of("return", ()).unwrap())
                .build()
                .unwrap(),
        )
        .build()
        .unwrap();

    let output = file.render(80).unwrap();
    assert!(output.contains("const x = 1;"), "code member: {output}");
    assert!(
        output.contains("// AUTO-GENERATED"),
        "spec member: {output}"
    );
    assert!(output.contains("function foo()"), "fun member: {output}");
}

#[test]
fn test_spec_with_imports() {
    #[derive(Debug)]
    struct TypedConstSpec(TypeName);

    impl Emittable for TypedConstSpec {
        fn emit_members(&self, _lang: &dyn CodeLang) -> Result<Vec<CodeBlock>, SigilStitchError> {
            let mut cb = CodeBlock::builder();
            cb.add_statement("const current: %T = null", (self.0.clone(),));
            Ok(vec![cb.build()?])
        }
    }

    let file = FileSpec::builder("test.ts")
        .add_spec(TypedConstSpec(TypeName::importable_type(
            "./models", "User",
        )))
        .build()
        .unwrap();

    let output = file.render(80).unwrap();
    assert!(
        output.contains("import type { User }"),
        "import should be collected from Spec member: {output}"
    );
    assert!(
        output.contains("const current: User = null;"),
        "body: {output}"
    );
}

#[test]
fn test_spec_error_propagation() {
    #[derive(Debug)]
    struct FailingSpec;

    impl Emittable for FailingSpec {
        fn emit_members(&self, _lang: &dyn CodeLang) -> Result<Vec<CodeBlock>, SigilStitchError> {
            Err(SigilStitchError::Render {
                context: "FailingSpec".into(),
                message: "intentional test error".into(),
            })
        }
    }

    let file = FileSpec::builder("test.ts")
        .add_spec(FailingSpec)
        .build()
        .unwrap();

    let err = file.render(80).unwrap_err();
    assert!(err.to_string().contains("intentional test error"), "{err}");
}

#[derive(Debug, Clone, Copy)]
enum FailingHook {
    Newtype,
    Function,
    Suffix,
}

#[derive(Debug)]
struct FailingHookLang(FailingHook);

impl RendererLang for FailingHookLang {
    fn file_extension(&self) -> &str {
        "fail"
    }

    fn line_comment_prefix(&self) -> &str {
        "//"
    }
}

impl CodeLang for FailingHookLang {
    #[allow(
        deprecated,
        reason = "exercise released generic and callable compatibility inputs"
    )]
    fn emit_newtype_decl(
        &self,
        _visibility: &str,
        name: &str,
        _type_params: &[TypeParamSpec],
        inner: &TypeName,
    ) -> Result<CodeBlock, SigilStitchError> {
        if matches!(self.0, FailingHook::Newtype) {
            return CodeBlock::of("%T %T", inner.clone());
        }
        CodeBlock::of(&format!("struct {name}(%T);"), inner.clone())
    }

    fn lower_function(
        &self,
        _function: sigil_stitch::lang::ValidatedFunction<'_>,
    ) -> Result<CodeBlock, SigilStitchError> {
        Err(SigilStitchError::Render {
            context: "lower_function".into(),
            message: "intentional hook error".into(),
        })
    }

    fn emit_type_close_suffix(
        &self,
        _kind: TypeKind,
        _impl_types: &[TypeName],
    ) -> Result<Option<CodeBlock>, SigilStitchError> {
        if matches!(self.0, FailingHook::Suffix) {
            return Err(SigilStitchError::Render {
                context: "emit_type_close_suffix".into(),
                message: "intentional hook error".into(),
            });
        }
        Ok(None)
    }
}

#[test]
#[allow(
    deprecated,
    reason = "exercise released generic and callable compatibility inputs"
)]
fn test_structured_hook_errors_propagate_from_file_render() {
    let newtype = TypeSpec::builder("Wrapped", TypeKind::Newtype)
        .extends(TypeName::primitive("String"))
        .build()
        .unwrap();
    let newtype_error =
        FileSpec::builder_with("wrapped.fail", FailingHookLang(FailingHook::Newtype))
            .add_type(newtype)
            .build()
            .unwrap()
            .render(80)
            .unwrap_err();
    assert!(
        newtype_error
            .to_string()
            .contains("expects 2 args but got 1"),
        "{newtype_error}"
    );

    let function = FunSpec::builder("display")
        .add_type_param(TypeParamSpec::new("T"))
        .build()
        .unwrap();
    let context_error =
        FileSpec::builder_with("display.fail", FailingHookLang(FailingHook::Function))
            .add_function(function)
            .build()
            .unwrap()
            .render(80)
            .unwrap_err();
    assert!(
        context_error.to_string().contains("lower_function"),
        "{context_error}"
    );

    let type_spec = TypeSpec::builder("Record", TypeKind::Struct)
        .build()
        .unwrap();
    let suffix_error = FileSpec::builder_with("record.fail", FailingHookLang(FailingHook::Suffix))
        .add_type(type_spec)
        .build()
        .unwrap()
        .render(80)
        .unwrap_err();
    assert!(
        suffix_error.to_string().contains("emit_type_close_suffix"),
        "{suffix_error}"
    );
}

#[test]
fn test_serde_rejects_spec_variant() {
    #[derive(Debug)]
    struct Dummy;

    impl Emittable for Dummy {
        fn emit_members(&self, _lang: &dyn CodeLang) -> Result<Vec<CodeBlock>, SigilStitchError> {
            Ok(vec![])
        }
    }

    let file = FileSpec::builder("test.ts")
        .add_spec(Dummy)
        .build()
        .unwrap();

    let err = serde_json::to_string(&file).unwrap_err();
    assert!(err.to_string().contains("cannot be serialized"), "{err}");
}

#[test]
fn validate_reports_unsupported_type_before_render() {
    let file = FileSpec::builder_with("user.bash", sigil_stitch::lang::bash::Bash::new())
        .add_type(TypeSpec::builder("User", TypeKind::Class).build().unwrap())
        .build()
        .unwrap();

    for error in [file.validate().unwrap_err(), file.render(80).unwrap_err()] {
        let SigilStitchError::FileSpecValidation {
            filename,
            error_count,
            errors,
        } = error
        else {
            panic!("expected FileSpecValidation, got {error:?}");
        };
        assert_eq!(filename, "user.bash");
        assert_eq!(error_count, 1);
        assert_eq!(errors.len(), 1);
        assert!(matches!(
            &errors[0],
            SigilStitchError::UnsupportedTypeKind { type_name, .. } if type_name == "User"
        ));
    }
}

#[test]
fn validate_aggregates_multiple_unsupported_types() {
    let file = FileSpec::builder_with("user.bash", sigil_stitch::lang::bash::Bash::new())
        .add_type(TypeSpec::builder("User", TypeKind::Class).build().unwrap())
        .add_type(
            TypeSpec::builder("Account", TypeKind::Class)
                .build()
                .unwrap(),
        )
        .build()
        .unwrap();

    let error = file.validate().unwrap_err();
    let SigilStitchError::FileSpecValidation {
        filename,
        error_count,
        errors,
    } = error
    else {
        panic!("expected FileSpecValidation, got {error:?}");
    };

    assert_eq!(filename, "user.bash");
    assert_eq!(error_count, 2);
    assert_eq!(errors.len(), 2);

    let mut names: Vec<_> = errors
        .iter()
        .map(|error| match error {
            SigilStitchError::UnsupportedTypeKind { type_name, .. } => type_name.as_str(),
            other => panic!("expected UnsupportedTypeKind, got {other:?}"),
        })
        .collect();
    names.sort_unstable();
    assert_eq!(names, ["Account", "User"]);

    let render_error = file.render(80).unwrap_err();
    assert!(matches!(
        render_error,
        SigilStitchError::FileSpecValidation { .. }
    ));
}

#[test]
fn add_spec_cannot_bypass_builtin_aggregate_validation() {
    let invalid_fun = FunSpec::builder("work").is_async().build().unwrap();
    let file = FileSpec::builder_with("mixed.bash", sigil_stitch::lang::bash::Bash::new())
        .add_spec(TypeSpec::builder("User", TypeKind::Class).build().unwrap())
        .add_spec(invalid_fun.clone())
        .add_function(invalid_fun)
        .build()
        .unwrap();

    let SigilStitchError::FileSpecValidation {
        error_count,
        errors,
        ..
    } = file.validate().unwrap_err()
    else {
        panic!("expected FileSpecValidation");
    };

    assert_eq!(error_count, 3);
    assert!(matches!(
        errors[0],
        SigilStitchError::UnsupportedTypeKind { .. }
    ));
    assert!(errors[1..].iter().all(|error| matches!(
        error,
        SigilStitchError::UnsupportedFunctionCapabilities { .. }
    )));
}

#[test]
fn validate_missing_lang_stays_direct() {
    let file = FileSpec::builder("empty.ts").build().unwrap();
    let json = serde_json::to_string(&file).unwrap();
    let deserialized: FileSpec = serde_json::from_str(&json).unwrap();

    let error = deserialized.validate().unwrap_err();
    assert!(matches!(
        error,
        SigilStitchError::MissingLang { ref filename } if filename == "empty.ts"
    ));
}

#[test]
fn legacy_adapter_defaults_to_permissive_capabilities() {
    let file = FileSpec::builder_with("wrapped.fail", FailingHookLang(FailingHook::Newtype))
        .add_type(
            TypeSpec::builder("Wrapper", TypeKind::Newtype)
                .extends(TypeName::primitive("String"))
                .build()
                .unwrap(),
        )
        .build()
        .unwrap();

    assert!(file.validate().is_ok());
}

#[test]
fn legacy_adapter_defaults_to_permissive_function_capabilities() {
    let fun = FunSpec::builder("work")
        .is_async()
        .body(CodeBlock::of("return 1", ()).unwrap())
        .build()
        .unwrap();
    let file = FileSpec::builder_with("work.fail", FailingHookLang(FailingHook::Newtype))
        .add_function(fun)
        .build()
        .unwrap();

    assert!(file.validate().is_ok());
}

#[test]
fn file_spec_builder_detects_extension_from_path_component_only() {
    for no_extension in [
        "rs",
        "dir.rs/foo",
        "dir.rs\\foo",
        "dir.rs/",
        "dir.rs\\.",
        "dir.rs/.",
        "dir.rs/..",
        "C:.ts",
        ".rs",
        "foo.",
        "Makefile",
    ] {
        let error = FileSpec::builder(no_extension).build().unwrap_err();
        let message = error.to_string();
        assert!(
            message.contains("no file extension"),
            "expected missing-extension error for {no_extension:?}, got: {message}"
        );
    }

    let unknown = FileSpec::builder("src/file.unknown").build().unwrap_err();
    assert!(
        unknown
            .to_string()
            .contains("unrecognized file extension '.unknown'"),
        "got: {unknown}"
    );

    for valid in ["src/dir.rs/user.ts", "src\\dir.rs\\user.ts", ".hidden.ts"] {
        let rendered = FileSpec::builder(valid)
            .add_code(
                CodeBlock::of(
                    "export const name: %T = null",
                    TypeName::optional(TypeName::primitive("string")),
                )
                .unwrap(),
            )
            .build()
            .unwrap()
            .render(80)
            .unwrap();
        assert!(
            rendered.contains("export const name: string | null = null"),
            "expected TypeScript rendering for {valid}, got: {rendered}"
        );
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum CheckedRewriteEvent {
    TryRewrite,
    LegacyRewrite,
    LowerFloat,
    LowerType,
    RenderImports,
    RenderStatement,
    RenderOpen,
    RenderClose,
    RenderTransition,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum RewriteFailPosition {
    Root,
    Nested,
    Sequence,
    Layout,
}

impl RewriteFailPosition {
    fn label(self) -> &'static str {
        match self {
            Self::Root => "root",
            Self::Nested => "nested",
            Self::Sequence => "sequence",
            Self::Layout => "layout",
        }
    }
}

#[derive(Debug)]
struct CheckedRewriteTraceLang {
    events: Rc<RefCell<Vec<CheckedRewriteEvent>>>,
    fail_on_marker: Rc<std::cell::Cell<bool>>,
}

impl RendererLang for CheckedRewriteTraceLang {
    fn file_extension(&self) -> &str {
        "checked"
    }

    fn line_comment_prefix(&self) -> &str {
        "//"
    }

    fn indent_unit(&self) -> &str {
        "  "
    }

    fn rewrite_nodes(&self, _nodes: &mut Vec<CodeNode>) {
        self.events
            .borrow_mut()
            .push(CheckedRewriteEvent::LegacyRewrite);
    }

    fn try_rewrite_nodes(&self, nodes: &mut Vec<CodeNode>) -> Result<(), SigilStitchError> {
        self.events
            .borrow_mut()
            .push(CheckedRewriteEvent::TryRewrite);
        if !self.fail_on_marker.get() {
            return Ok(());
        }
        sigil_stitch::lang::rewrite::try_walk_nodes_mut(nodes, |slice| {
            if slice.iter().any(
                |node| matches!(node, CodeNode::Literal(text) if text.contains("FAIL_REWRITE")),
            ) {
                // Intentionally leave unbalanced structure before returning Err to ensure
                // post-rewrite validation does not mask the adapter error.
                slice.push(CodeNode::Dedent);
                return Err(SigilStitchError::Render {
                    context: "checked-source-rewrite".to_string(),
                    message: "adapter rewrite rejected source node".to_string(),
                });
            }
            Ok(())
        })
    }

    fn lower_float_value(
        &self,
        _value: &sigil_stitch::float_value::FloatValue,
    ) -> Result<CodeBlock, SigilStitchError> {
        self.events
            .borrow_mut()
            .push(CheckedRewriteEvent::LowerFloat);
        CodeBlock::of("0.0f32", ())
    }

    fn lower_type_name(&self, type_name: &TypeName) -> Result<CodeBlock, SigilStitchError> {
        self.events
            .borrow_mut()
            .push(CheckedRewriteEvent::LowerType);
        CodeBlock::of("%T", (type_name.clone(),))
    }

    fn render_statement_end(&self) -> Result<&str, SigilStitchError> {
        self.events
            .borrow_mut()
            .push(CheckedRewriteEvent::RenderStatement);
        Ok(";")
    }

    fn render_block_open(
        &self,
        _intent: BlockIntent,
        _condition: &str,
    ) -> Result<&str, SigilStitchError> {
        self.events
            .borrow_mut()
            .push(CheckedRewriteEvent::RenderOpen);
        Ok(" {")
    }

    fn render_block_close(
        &self,
        _intent: BlockIntent,
        _condition: &str,
    ) -> Result<&str, SigilStitchError> {
        self.events
            .borrow_mut()
            .push(CheckedRewriteEvent::RenderClose);
        Ok("}")
    }

    fn render_branch_transition(
        &self,
        _intent: BlockIntent,
        _condition: &str,
    ) -> Result<String, SigilStitchError> {
        self.events
            .borrow_mut()
            .push(CheckedRewriteEvent::RenderTransition);
        Ok("} ".to_string())
    }
}

impl CodeLang for CheckedRewriteTraceLang {
    fn render_imports(&self, imports: &ImportGroup) -> String {
        self.events
            .borrow_mut()
            .push(CheckedRewriteEvent::RenderImports);
        imports
            .entries()
            .iter()
            .map(|entry| format!("import {} from {}", entry.name, entry.module))
            .collect::<Vec<_>>()
            .join("\n")
    }
}

fn positioned_checked_rewrite_block(position: RewriteFailPosition, pretty: bool) -> CodeBlock {
    let mut marker = if pretty {
        CodeBlock::of("FAIL_REWRITE%Wtail", ()).unwrap()
    } else {
        CodeBlock::of("FAIL_REWRITE tail", ()).unwrap()
    };

    let mut builder = CodeBlock::builder();
    builder.begin_control_flow_with_intent(BlockIntent::If, "if ready", ());
    builder.add_statement(
        "%T %L",
        (
            TypeName::importable_type("./never-lowered", "NeverLowered"),
            sigil_stitch::float_value::FloatValue::Binary32(0),
        ),
    );
    builder.next_control_flow_with_intent(BlockIntent::Else, "else", ());
    builder.add_statement("fallback", ());
    builder.end_control_flow();
    let mut block = builder.build().unwrap();

    match position {
        RewriteFailPosition::Root => {
            let marker_nodes = std::mem::take(marker.nodes_mut());
            block.nodes_mut().splice(0..0, marker_nodes);
            assert!(block.nodes_mut().iter().any(
                |node| matches!(node, CodeNode::Literal(text) if text.contains("FAIL_REWRITE"))
            ));
        }
        RewriteFailPosition::Nested => {
            block.nodes_mut().insert(0, CodeNode::Nested(marker));
            assert!(matches!(
                block.nodes_mut().first(),
                Some(CodeNode::Nested(_))
            ));
        }
        RewriteFailPosition::Sequence => {
            let marker_nodes = std::mem::take(marker.nodes_mut());
            block
                .nodes_mut()
                .insert(0, CodeNode::Sequence(marker_nodes));
            assert!(matches!(
                block.nodes_mut().first(),
                Some(CodeNode::Sequence(_))
            ));
        }
        RewriteFailPosition::Layout => {
            let mut layout = CodeBlock::__sigil_layout(marker, true, false, "(", ")", "(", ")");
            let layout_nodes = std::mem::take(layout.nodes_mut());
            block.nodes_mut().splice(0..0, layout_nodes);
            assert!(matches!(
                block.nodes_mut().first(),
                Some(CodeNode::Layout(_))
            ));
        }
    }

    block
}

#[test]
fn checked_rewrite_errors_abort_before_lowering_imports_and_rendering_at_every_position() {
    let expected_standalone_success = [
        CheckedRewriteEvent::TryRewrite,
        CheckedRewriteEvent::LowerType,
        CheckedRewriteEvent::LowerFloat,
        CheckedRewriteEvent::RenderOpen,
        CheckedRewriteEvent::RenderStatement,
        CheckedRewriteEvent::RenderTransition,
        CheckedRewriteEvent::RenderOpen,
        CheckedRewriteEvent::RenderStatement,
        CheckedRewriteEvent::RenderClose,
    ];
    let expected_file_success = [
        CheckedRewriteEvent::TryRewrite,
        CheckedRewriteEvent::LowerType,
        CheckedRewriteEvent::LowerFloat,
        CheckedRewriteEvent::RenderImports,
        CheckedRewriteEvent::RenderOpen,
        CheckedRewriteEvent::RenderStatement,
        CheckedRewriteEvent::RenderTransition,
        CheckedRewriteEvent::RenderOpen,
        CheckedRewriteEvent::RenderStatement,
        CheckedRewriteEvent::RenderClose,
    ];

    for position in [
        RewriteFailPosition::Root,
        RewriteFailPosition::Nested,
        RewriteFailPosition::Sequence,
        RewriteFailPosition::Layout,
    ] {
        for pretty in [false, true] {
            let block = positioned_checked_rewrite_block(position, pretty);

            // Standalone rendering fails closed with zero later events and untouched block.
            let standalone_events = Rc::new(RefCell::new(Vec::new()));
            let standalone_fail = Rc::new(std::cell::Cell::new(true));
            let standalone_lang = CheckedRewriteTraceLang {
                events: standalone_events.clone(),
                fail_on_marker: standalone_fail.clone(),
            };
            let standalone_err = block.render_standalone(&standalone_lang, 80).unwrap_err();
            assert!(
                matches!(
                    standalone_err,
                    SigilStitchError::Render { ref context, ref message }
                        if context == "checked-source-rewrite"
                            && message == "adapter rewrite rejected source node"
                ),
                "position={}, pretty={pretty}: unexpected standalone error {standalone_err:?}",
                position.label()
            );
            assert_eq!(
                standalone_events.borrow().as_slice(),
                &[CheckedRewriteEvent::TryRewrite],
                "position={}, pretty={pretty}: unexpected standalone events",
                position.label()
            );

            // Re-rendering the same standalone block after disabling failure proves the
            // original block stayed untouched and exercises every downstream hook.
            standalone_events.borrow_mut().clear();
            standalone_fail.set(false);
            let standalone_ok = block.render_standalone(&standalone_lang, 80).unwrap();
            assert!(standalone_ok.contains("NeverLowered 0.0f32;"));
            assert_eq!(
                standalone_events.borrow().as_slice(),
                &expected_standalone_success,
                "position={}, pretty={pretty}: unexpected standalone recovery events",
                position.label()
            );

            // FileSpec rendering fails closed with zero later events and leaves its stored
            // block untouched.
            let file_events = Rc::new(RefCell::new(Vec::new()));
            let file_fail = Rc::new(std::cell::Cell::new(true));
            let file = FileSpec::builder_with(
                "rewrite.checked",
                CheckedRewriteTraceLang {
                    events: file_events.clone(),
                    fail_on_marker: file_fail.clone(),
                },
            )
            .add_code(block)
            .build()
            .unwrap();

            // FileSpec::validate() must never invoke try_rewrite_nodes.
            file.validate().unwrap();
            assert!(
                file_events.borrow().is_empty(),
                "position={}, pretty={pretty}: FileSpec::validate must not call try_rewrite_nodes",
                position.label()
            );

            let file_err = file.render(80).unwrap_err();
            assert!(
                matches!(
                    file_err,
                    SigilStitchError::Render { ref context, ref message }
                        if context == "checked-source-rewrite"
                            && message == "adapter rewrite rejected source node"
                ),
                "position={}, pretty={pretty}: unexpected file error {file_err:?}",
                position.label()
            );
            assert_eq!(
                file_events.borrow().as_slice(),
                &[CheckedRewriteEvent::TryRewrite],
                "position={}, pretty={pretty}: unexpected file events",
                position.label()
            );

            // Re-rendering the same FileSpec after disabling failure proves the file's
            // stored CodeBlock was not corrupted by the pushed Dedent and confirms the
            // fixture exercises lowering, imports, and every terminal renderer hook.
            file_events.borrow_mut().clear();
            file_fail.set(false);
            let file_ok = file.render(80).unwrap();
            assert!(file_ok.contains("import NeverLowered from ./never-lowered"));
            assert!(file_ok.contains(&standalone_ok));
            assert_eq!(
                file_events.borrow().as_slice(),
                &expected_file_success,
                "position={}, pretty={pretty}: unexpected file recovery events",
                position.label()
            );
        }
    }
}

#[test]
fn dual_override_adapter_invokes_only_try_rewrite_nodes_once_per_source_block() {
    #[derive(Debug)]
    struct DualRewriteLang {
        try_calls: Rc<std::cell::Cell<usize>>,
        legacy_calls: Rc<std::cell::Cell<usize>>,
    }

    impl RendererLang for DualRewriteLang {
        fn file_extension(&self) -> &str {
            "dual"
        }

        fn line_comment_prefix(&self) -> &str {
            "//"
        }

        fn rewrite_nodes(&self, nodes: &mut Vec<CodeNode>) {
            self.legacy_calls.set(self.legacy_calls.get() + 1);
            for node in nodes {
                if let CodeNode::Literal(text) = node {
                    text.push_str("_LEGACY");
                }
            }
        }

        fn try_rewrite_nodes(&self, nodes: &mut Vec<CodeNode>) -> Result<(), SigilStitchError> {
            self.try_calls.set(self.try_calls.get() + 1);
            sigil_stitch::lang::rewrite::try_walk_nodes_mut(nodes, |slice| {
                for node in slice {
                    if let CodeNode::Literal(text) = node {
                        text.push_str("_CHECKED");
                    }
                }
                Ok(())
            })
        }
    }

    impl CodeLang for DualRewriteLang {}

    let try_calls = Rc::new(std::cell::Cell::new(0));
    let legacy_calls = Rc::new(std::cell::Cell::new(0));
    let standalone_lang = DualRewriteLang {
        try_calls: try_calls.clone(),
        legacy_calls: legacy_calls.clone(),
    };

    let block = CodeBlock::of("root %L", (CodeBlock::of("child", ()).unwrap(),)).unwrap();
    let rendered = block.render_standalone(&standalone_lang, 80).unwrap();
    assert_eq!(rendered, "root _CHECKEDchild_CHECKED");
    assert_eq!(try_calls.get(), 1);
    assert_eq!(legacy_calls.get(), 0);

    try_calls.set(0);
    let file = FileSpec::builder_with(
        "dual.dual",
        DualRewriteLang {
            try_calls: try_calls.clone(),
            legacy_calls: legacy_calls.clone(),
        },
    )
    .header(CodeBlock::of("hdr", ()).unwrap())
    .add_code(CodeBlock::of("body", ()).unwrap())
    .build()
    .unwrap();

    file.validate().unwrap();
    assert_eq!(try_calls.get(), 0);
    assert_eq!(legacy_calls.get(), 0);

    let file_rendered = file.render(80).unwrap();
    assert!(file_rendered.contains("hdr_CHECKED"));
    assert!(file_rendered.contains("body_CHECKED"));
    assert!(!file_rendered.contains("_LEGACY"));
    assert_eq!(try_calls.get(), 2);
    assert_eq!(legacy_calls.get(), 0);
}

#[test]
fn legacy_rewrite_nodes_adapter_runs_once_per_source_block_through_default_bridge() {
    #[derive(Debug)]
    struct LegacyRewriteOnlyLang {
        legacy_calls: Rc<std::cell::Cell<usize>>,
    }

    impl RendererLang for LegacyRewriteOnlyLang {
        fn file_extension(&self) -> &str {
            "legacyrw"
        }

        fn line_comment_prefix(&self) -> &str {
            "//"
        }

        fn rewrite_nodes(&self, nodes: &mut Vec<CodeNode>) {
            self.legacy_calls.set(self.legacy_calls.get() + 1);
            sigil_stitch::lang::rewrite::walk_nodes_mut(nodes, &|slice| {
                for node in slice {
                    if let CodeNode::Literal(text) = node {
                        text.push_str("_LEGACY");
                    }
                }
            });
        }
    }

    impl CodeLang for LegacyRewriteOnlyLang {}

    let legacy_calls = Rc::new(std::cell::Cell::new(0));
    let standalone_lang = LegacyRewriteOnlyLang {
        legacy_calls: legacy_calls.clone(),
    };
    let block = CodeBlock::of("root %L", (CodeBlock::of("child", ()).unwrap(),)).unwrap();
    assert_eq!(
        block.render_standalone(&standalone_lang, 80).unwrap(),
        "root _LEGACYchild_LEGACY"
    );
    assert_eq!(legacy_calls.get(), 1);

    legacy_calls.set(0);
    let file = FileSpec::builder_with(
        "legacy.legacyrw",
        LegacyRewriteOnlyLang {
            legacy_calls: legacy_calls.clone(),
        },
    )
    .header(CodeBlock::of("hdr", ()).unwrap())
    .add_code(CodeBlock::of("body", ()).unwrap())
    .build()
    .unwrap();
    let rendered = file.render(80).unwrap();
    assert!(rendered.contains("hdr_LEGACY"));
    assert!(rendered.contains("body_LEGACY"));
    assert_eq!(legacy_calls.get(), 2);
}

#[test]
fn multi_block_file_checked_rewrite_failures_preserve_order_immutability_and_skip_non_source_inputs()
 {
    #[derive(Debug, Clone, PartialEq, Eq)]
    enum MultiBlockEvent {
        TryRewrite(&'static str),
        LowerType(String),
        LowerFloat,
        ResolveImports,
        ValidateImports,
        RenderImports,
        RenderStatement,
    }

    #[derive(Debug)]
    struct MultiBlockCheckedLang {
        events: Rc<RefCell<Vec<MultiBlockEvent>>>,
        fail_target: Rc<RefCell<Option<&'static str>>>,
    }

    impl RendererLang for MultiBlockCheckedLang {
        fn file_extension(&self) -> &str {
            "multichecked"
        }

        fn line_comment_prefix(&self) -> &str {
            "//"
        }

        fn try_rewrite_nodes(&self, nodes: &mut Vec<CodeNode>) -> Result<(), SigilStitchError> {
            let label = nodes
                .iter()
                .find_map(|node| match node {
                    CodeNode::Literal(text) => ["HEADER_BLOCK", "MEMBER_0", "MEMBER_1", "MEMBER_2"]
                        .into_iter()
                        .find(|marker| text.contains(marker)),
                    _ => None,
                })
                .unwrap_or("UNEXPECTED");
            self.events
                .borrow_mut()
                .push(MultiBlockEvent::TryRewrite(label));
            if *self.fail_target.borrow() == Some(label) {
                nodes.push(CodeNode::Dedent);
                return Err(SigilStitchError::Render {
                    context: label.to_string(),
                    message: "multi-block rewrite rejected".to_string(),
                });
            }
            Ok(())
        }

        fn lower_float_value(
            &self,
            _value: &sigil_stitch::float_value::FloatValue,
        ) -> Result<CodeBlock, SigilStitchError> {
            self.events.borrow_mut().push(MultiBlockEvent::LowerFloat);
            // Include a failure marker to prove lowering output never re-enters try_rewrite_nodes.
            CodeBlock::of("FLOAT_MEMBER_1", ())
        }

        fn lower_type_name(&self, type_name: &TypeName) -> Result<CodeBlock, SigilStitchError> {
            let label = match type_name {
                TypeName::Importable { name, .. }
                | TypeName::Primitive(name)
                | TypeName::Raw(name) => name.clone(),
                _ => "other".to_string(),
            };
            self.events
                .borrow_mut()
                .push(MultiBlockEvent::LowerType(label));
            CodeBlock::of("%T", (type_name.clone(),))
        }

        fn render_statement_end(&self) -> Result<&str, SigilStitchError> {
            self.events
                .borrow_mut()
                .push(MultiBlockEvent::RenderStatement);
            Ok(";")
        }
    }

    impl CodeLang for MultiBlockCheckedLang {
        fn validate_resolved_imports(
            &self,
            _imports: &ImportGroup,
        ) -> Result<(), SigilStitchError> {
            self.events
                .borrow_mut()
                .push(MultiBlockEvent::ValidateImports);
            Ok(())
        }

        fn render_imports(&self, imports: &ImportGroup) -> String {
            self.events
                .borrow_mut()
                .push(MultiBlockEvent::RenderImports);
            imports
                .entries()
                .iter()
                .map(|entry| {
                    format!(
                        "import {} as {} from {}",
                        entry.name,
                        entry.resolved_name(),
                        entry.module
                    )
                })
                .collect::<Vec<_>>()
                .join("\n")
        }
    }

    struct SpyConflictResolver {
        events: Rc<RefCell<Vec<MultiBlockEvent>>>,
    }

    impl ImportAliasConflictResolver for SpyConflictResolver {
        fn resolve(
            &self,
            conflicts: &ImportAliasConflicts<'_>,
        ) -> Result<Vec<ImportAliasAssignment>, ImportAliasRejection> {
            self.events
                .borrow_mut()
                .push(MultiBlockEvent::ResolveImports);
            Ok(conflicts
                .conflicts()
                .iter()
                .flat_map(|conflict| conflict.claims())
                .map(|claim| {
                    let alias = if claim.module() == "./a" {
                        "ADup"
                    } else {
                        "BDup"
                    };
                    ImportAliasAssignment::new(claim.id(), alias)
                })
                .collect())
        }
    }

    let events = Rc::new(RefCell::new(Vec::new()));
    let fail_target = Rc::new(RefCell::new(Some("HEADER_BLOCK")));
    let resolver = SpyConflictResolver {
        events: events.clone(),
    };

    let mut member0 = CodeBlock::builder();
    member0.add_statement(
        "MEMBER_0 %T %T %L",
        (
            TypeName::importable_type("./a", "Dup"),
            TypeName::importable_type("./b", "Dup"),
            sigil_stitch::float_value::FloatValue::Binary32(0),
        ),
    );

    let file = FileSpec::builder_with(
        "multi.multichecked",
        MultiBlockCheckedLang {
            events: events.clone(),
            fail_target: fail_target.clone(),
        },
    )
    .header(CodeBlock::of("HEADER_BLOCK", ()).unwrap())
    .add_code(member0.build().unwrap())
    .add_raw("RAW_CONTENT_HEADER_BLOCK_MEMBER_1")
    .add_raw_with_imports(
        "RAW_WITH_IMPORTS_MEMBER_1",
        vec![TypeName::importable_type("./raw-meta", "RawMeta")],
    )
    .add_code(CodeBlock::of("MEMBER_1", ()).unwrap())
    .add_code(CodeBlock::of("MEMBER_2", ()).unwrap())
    .build()
    .unwrap();

    // (a) Failing header stops immediately after header rewrite with zero later events.
    let header_err = file
        .render_with_import_alias_resolver(80, &resolver)
        .unwrap_err();
    assert!(matches!(
        header_err,
        SigilStitchError::Render { ref context, ref message }
            if context == "HEADER_BLOCK" && message == "multi-block rewrite rejected"
    ));
    assert_eq!(
        events.borrow().as_slice(),
        &[MultiBlockEvent::TryRewrite("HEADER_BLOCK")]
    );

    // (b) Passing header + member[0] + raw metadata, failing member[1] aborts before
    // member[2], import alias resolution, import validation, import rendering, and rendering.
    events.borrow_mut().clear();
    *fail_target.borrow_mut() = Some("MEMBER_1");
    let member1_err = file
        .render_with_import_alias_resolver(80, &resolver)
        .unwrap_err();
    assert!(matches!(
        member1_err,
        SigilStitchError::Render { ref context, ref message }
            if context == "MEMBER_1" && message == "multi-block rewrite rejected"
    ));
    assert_eq!(
        events.borrow().as_slice(),
        &[
            MultiBlockEvent::TryRewrite("HEADER_BLOCK"),
            MultiBlockEvent::TryRewrite("MEMBER_0"),
            MultiBlockEvent::LowerType("Dup".to_string()),
            MultiBlockEvent::LowerType("Dup".to_string()),
            MultiBlockEvent::LowerFloat,
            MultiBlockEvent::LowerType("RawMeta".to_string()),
            MultiBlockEvent::TryRewrite("MEMBER_1"),
        ]
    );

    // (c) Disabling failure and re-rendering the same FileSpec proves header and member
    // blocks stayed untouched and rewrites ran exactly once for each of the 4 owned blocks
    // (never for RawContent, RawContentWithImports, or float/type lowering outputs).
    events.borrow_mut().clear();
    *fail_target.borrow_mut() = None;
    let rendered = file
        .render_with_import_alias_resolver(80, &resolver)
        .unwrap();
    assert_eq!(
        events.borrow().as_slice(),
        &[
            MultiBlockEvent::TryRewrite("HEADER_BLOCK"),
            MultiBlockEvent::TryRewrite("MEMBER_0"),
            MultiBlockEvent::LowerType("Dup".to_string()),
            MultiBlockEvent::LowerType("Dup".to_string()),
            MultiBlockEvent::LowerFloat,
            MultiBlockEvent::LowerType("RawMeta".to_string()),
            MultiBlockEvent::TryRewrite("MEMBER_1"),
            MultiBlockEvent::TryRewrite("MEMBER_2"),
            MultiBlockEvent::ResolveImports,
            MultiBlockEvent::ValidateImports,
            MultiBlockEvent::RenderImports,
            MultiBlockEvent::RenderStatement,
        ]
    );
    let rewrite_count = events
        .borrow()
        .iter()
        .filter(|event| matches!(event, MultiBlockEvent::TryRewrite(_)))
        .count();
    assert_eq!(rewrite_count, 4);
    assert!(rendered.contains("HEADER_BLOCK"));
    assert!(rendered.contains("import Dup as ADup from ./a"));
    assert!(rendered.contains("import Dup as BDup from ./b"));
    assert!(rendered.contains("import RawMeta as RawMeta from ./raw-meta"));
    assert!(rendered.contains("MEMBER_0 ADup BDup FLOAT_MEMBER_1;"));
    assert!(rendered.contains("RAW_CONTENT_HEADER_BLOCK_MEMBER_1"));
    assert!(rendered.contains("RAW_WITH_IMPORTS_MEMBER_1"));
    assert!(rendered.contains("MEMBER_1"));
    assert!(rendered.contains("MEMBER_2"));
}
