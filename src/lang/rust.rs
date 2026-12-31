use crate::code_block::CodeBlock;
use crate::error::{FunctionLoweringError, ImportError, SigilStitchError};
use crate::import::{ImportEntry, ImportGroup};
use crate::lang::capability::{
    ClosedSumCapabilityProfile, ClosedSumCaseForm, FunctionBodyPolicy, FunctionCapability,
    FunctionCapabilityProfile, FunctionContext, FunctionForm, LanguageCapabilities, TypeCapability,
    TypeDeclarationCapability, TypeKindCapabilityProfile, VariantCapability,
    VariantCapabilityProfile,
};
use crate::lang::{CodeLang, RendererLang};
use crate::spec::modifiers::{DeclarationContext, TypeKind, Visibility};

/// Rust language implementation.
#[derive(Debug, Clone)]
pub struct Rust {
    /// Indent with this string (default: "    ").
    pub indent: String,
    /// File extension (default: "rs").
    pub extension: String,
}

impl Default for Rust {
    fn default() -> Self {
        Self {
            indent: "    ".to_string(),
            extension: "rs".to_string(),
        }
    }
}

impl Rust {
    /// Create a new Rust language instance.
    pub fn new() -> Self {
        Self::default()
    }

    /// Set the indent string (e.g., `"    "` for 4-space rustfmt default, `"\t"` for tabs).
    pub fn with_indent(mut self, s: &str) -> Self {
        self.indent = s.to_string();
        self
    }

    /// Set the file extension (default: `"rs"`).
    pub fn with_extension(mut self, s: &str) -> Self {
        self.extension = s.to_string();
        self
    }

    /// Returns whether Rust can use `name` as a field name, including as a raw identifier.
    ///
    /// Supply the unescaped name. If this returns `true`, pass that same name to
    /// [`FieldSpec`](crate::spec::field_spec::FieldSpec) and `$N` or `%N`.
    /// They add `r#` when needed. For example, pass `box`, not `r#box`.
    ///
    /// This checks only the name, not collisions or the rest of the declaration.
    ///
    /// ```
    /// use sigil_stitch::lang::rust::Rust;
    ///
    /// let lang = Rust::new();
    /// assert!(lang.is_usable_field_name("value"));
    /// assert!(lang.is_usable_field_name("box"));
    /// assert!(!lang.is_usable_field_name("self"));
    /// assert!(!lang.is_usable_field_name("r#box"));
    /// ```
    #[must_use]
    pub fn is_usable_field_name(&self, name: &str) -> bool {
        crate::lang::field_lowering::rust::is_usable_field_name(name)
    }

    fn render_import_group(&self, entries: &[&ImportEntry], width: usize, lines: &mut Vec<String>) {
        // Order `self` < `super` < `crate` with Rust 2024 version sorting.
        let mut by_module: std::collections::BTreeMap<ModuleSortKey<'_>, Vec<&ImportEntry>> =
            std::collections::BTreeMap::new();
        for entry in entries {
            by_module
                .entry(ModuleSortKey(entry.module.as_str()))
                .or_default()
                .push(entry);
        }
        for (ModuleSortKey(module), items) in &by_module {
            if items.len() == 1 {
                let entry = items[0];
                if let Some(alias) = &entry.alias {
                    lines.push(format!("use {module}::{} as {alias};", entry.name));
                } else {
                    lines.push(format!("use {module}::{};", entry.name));
                }
            } else {
                let mut specs: Vec<String> = items
                    .iter()
                    .map(|e| {
                        if let Some(alias) = &e.alias {
                            format!("{} as {alias}", e.name)
                        } else {
                            e.name.clone()
                        }
                    })
                    .collect();
                specs.sort_by(|left, right| import_spec_cmp(left, right));
                lines.push(self.format_grouped_import(module, &specs, width));
            }
        }
    }

    fn format_grouped_import(&self, module: &str, specs: &[String], width: usize) -> String {
        let joined = specs.join(", ");
        let single_line = format!("use {module}::{{{joined}}};");
        if crate::code_renderer::text_display_width(&single_line) <= width {
            return single_line;
        }

        // First try a single indented line inside `{...}` (rustfmt's Horizontal-in-block
        // step allows filling up to `width` inclusive when all items fit on one line).
        let indent_width = crate::code_renderer::text_display_width(&self.indent);
        let one_indented_width = indent_width
            .saturating_add(crate::code_renderer::text_display_width(&joined))
            .saturating_add(1);
        if one_indented_width <= width {
            return format!("use {module}::{{\n{}{joined},\n}};", self.indent);
        }

        // Multi-line `Mixed` packing reserves one trailing column (`< width`) on every line.
        let mut out = format!("use {module}::{{\n");
        let mut current = String::new();
        let mut col = indent_width;

        for spec in specs {
            let spec_width = crate::code_renderer::text_display_width(spec);
            let added = if current.is_empty() {
                spec_width.saturating_add(1)
            } else {
                // Leading space + spec + trailing comma.
                spec_width.saturating_add(2)
            };
            let next_col = col.saturating_add(added);
            if !current.is_empty() && next_col >= width {
                out.push_str(&self.indent);
                out.push_str(&current);
                out.push('\n');
                current.clear();
                current.push_str(spec);
                current.push(',');
                col = indent_width.saturating_add(spec_width.saturating_add(1));
            } else {
                if !current.is_empty() {
                    current.push(' ');
                }
                current.push_str(spec);
                current.push(',');
                col = next_col;
            }
        }
        if !current.is_empty() {
            out.push_str(&self.indent);
            out.push_str(&current);
            out.push('\n');
        }
        out.push_str("};");
        out
    }
}

/// Build the structured `= rhs` layout of a Rust `type`, `let`, `const`, or
/// `static` statement authored inside `sigil_quote!(Rust { ... })`.
#[doc(hidden)]
pub fn __sigil_attached_equals_rhs(rhs: CodeBlock) -> CodeBlock {
    crate::lang::rust_layout::attached_rhs(crate::lang::rust_layout::AttachedRhsPrefix::Equals, rhs)
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
enum ModuleSortOrder {
    Self_,
    Super,
    Crate,
    Other,
}

fn module_sort_order(module: &str) -> ModuleSortOrder {
    if module == "self" || module.starts_with("self::") {
        ModuleSortOrder::Self_
    } else if module == "super" || module.starts_with("super::") {
        ModuleSortOrder::Super
    } else if module == "crate" || module.starts_with("crate::") {
        ModuleSortOrder::Crate
    } else {
        ModuleSortOrder::Other
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
struct ModuleSortKey<'a>(&'a str);

impl Ord for ModuleSortKey<'_> {
    fn cmp(&self, other: &Self) -> std::cmp::Ordering {
        module_sort_order(self.0)
            .cmp(&module_sort_order(other.0))
            .then_with(|| {
                let mut left = self.0.split("::");
                let mut right = other.0.split("::");
                loop {
                    match (left.next(), right.next()) {
                        (Some(lhs), Some(rhs)) => {
                            let ord = version_sort_cmp(lhs, rhs);
                            if ord != std::cmp::Ordering::Equal {
                                return ord;
                            }
                        }
                        (None, None) => return std::cmp::Ordering::Equal,
                        (None, Some(_)) => return std::cmp::Ordering::Less,
                        (Some(_), None) => return std::cmp::Ordering::Greater,
                    }
                }
            })
    }
}

impl PartialOrd for ModuleSortKey<'_> {
    fn partial_cmp(&self, other: &Self) -> Option<std::cmp::Ordering> {
        Some(self.cmp(other))
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
enum ImportItemOrder {
    Self_,
    Super,
    Named,
}

fn import_item_order(spec: &str) -> ImportItemOrder {
    match spec.split_once(" as ").map_or(spec, |(name, _)| name) {
        "self" => ImportItemOrder::Self_,
        "super" => ImportItemOrder::Super,
        _ => ImportItemOrder::Named,
    }
}

fn import_spec_cmp(left: &str, right: &str) -> std::cmp::Ordering {
    import_item_order(left)
        .cmp(&import_item_order(right))
        .then_with(|| version_sort_cmp(left, right))
}

/// Rust 2024 edition version-sort comparator used by `rustfmt` for imports.
///
/// Runs of ASCII digits compare numerically (with arbitrary precision) while
/// non-digit spans compare lexicographically.
fn version_sort_cmp(left: &str, right: &str) -> std::cmp::Ordering {
    let lb = left.as_bytes();
    let rb = right.as_bytes();
    let (mut li, mut ri) = (0, 0);

    while li < lb.len() && ri < rb.len() {
        if lb[li].is_ascii_digit() && rb[ri].is_ascii_digit() {
            let le = lb[li..]
                .iter()
                .position(|b| !b.is_ascii_digit())
                .map_or(lb.len(), |offset| li + offset);
            let re = rb[ri..]
                .iter()
                .position(|b| !b.is_ascii_digit())
                .map_or(rb.len(), |offset| ri + offset);
            let l_digits = &lb[li..le];
            let r_digits = &rb[ri..re];
            let l_sig = l_digits
                .iter()
                .position(|&b| b != b'0')
                .map_or(&l_digits[l_digits.len()..], |offset| &l_digits[offset..]);
            let r_sig = r_digits
                .iter()
                .position(|&b| b != b'0')
                .map_or(&r_digits[r_digits.len()..], |offset| &r_digits[offset..]);
            let ord = l_sig
                .len()
                .cmp(&r_sig.len())
                .then_with(|| l_sig.cmp(r_sig))
                .then_with(|| l_digits.len().cmp(&r_digits.len()));
            if ord != std::cmp::Ordering::Equal {
                return ord;
            }
            li = le;
            ri = re;
        } else {
            let ord = lb[li].cmp(&rb[ri]);
            if ord != std::cmp::Ordering::Equal {
                return ord;
            }
            li += 1;
            ri += 1;
        }
    }

    (lb.len() - li).cmp(&(rb.len() - ri))
}

const RUST_RESERVED: &[&str] = &[
    // Strict keywords (2024 edition)
    "as", "async", "await", "break", "const", "continue", "crate", "dyn", "else", "enum", "extern",
    "false", "fn", "for", "if", "impl", "in", "let", "loop", "match", "mod", "move", "mut", "pub",
    "ref", "return", "self", "Self", "static", "struct", "super", "trait", "true", "type",
    "unsafe", "use", "where", "while",
    // Reserved keywords (cannot be used as identifiers)
    "abstract", "become", "box", "do", "final", "gen", "macro", "override", "priv", "try", "typeof",
    "unsized", "virtual", "yield",
];

pub(crate) fn is_valid_lifetime_parameter_name(name: &str) -> bool {
    let Some(identifier) = name.strip_prefix('\'') else {
        return false;
    };
    identifier != "_"
        && identifier != "static"
        && crate::lang::type_lowering::is_identifier(identifier)
        && !RUST_RESERVED.contains(&identifier)
}

pub(crate) fn is_valid_generic_lifetime_bound(
    bound: &crate::type_name::TypeName,
    type_params: &[crate::spec::where_spec::GenericParamView<'_>],
) -> bool {
    let name = match bound {
        crate::type_name::TypeName::Primitive(name)
        | crate::type_name::TypeName::Raw(name)
        | crate::type_name::TypeName::Parameter(name) => name,
        _ => return false,
    };
    name == "'static"
        || type_params.iter().any(|parameter| {
            parameter.is_lifetime()
                && parameter.name() == name
                && is_valid_lifetime_parameter_name(parameter.name())
        })
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) enum LifetimeSubjectOutcome<'a> {
    Name(&'a str),
    NotLifetime,
    InvalidShape,
}

pub(super) fn classify_lifetime_subject(
    subject: &crate::type_name::TypeName,
) -> LifetimeSubjectOutcome<'_> {
    use crate::type_name::TypeName;

    match subject {
        TypeName::Primitive(name) | TypeName::Raw(name) | TypeName::Parameter(name)
            if name.starts_with('\'') =>
        {
            LifetimeSubjectOutcome::Name(name)
        }
        _ if lifetime_head_name(subject).is_some() => LifetimeSubjectOutcome::InvalidShape,
        _ => LifetimeSubjectOutcome::NotLifetime,
    }
}

fn lifetime_head_name(type_name: &crate::type_name::TypeName) -> Option<&str> {
    use crate::type_name::TypeName;

    match type_name {
        TypeName::Primitive(name)
        | TypeName::Raw(name)
        | TypeName::Parameter(name)
        | TypeName::Importable { name, .. }
            if name.starts_with('\'') =>
        {
            Some(name)
        }
        TypeName::Application { base, .. } => lifetime_head_name(base),
        _ => None,
    }
}

fn is_valid_import_alias(alias: &str) -> bool {
    let mut characters = alias.chars();
    alias != "_"
        && characters
            .next()
            .is_some_and(|character| character == '_' || unicode_ident::is_xid_start(character))
        && characters.all(unicode_ident::is_xid_continue)
        && !RUST_RESERVED.contains(&alias)
}

#[deny(deprecated)]
impl RendererLang for Rust {
    fn lower_type_name(
        &self,
        type_name: &crate::type_name::TypeName,
    ) -> Result<crate::code_block::CodeBlock, crate::error::SigilStitchError> {
        crate::lang::type_name_lowering::rust(type_name)
    }

    fn lower_float_value(
        &self,
        value: &crate::float_value::FloatValue,
    ) -> Result<CodeBlock, SigilStitchError> {
        use crate::float_value::FloatValue;
        use crate::type_name::TypeName;

        let (primitive, bits) = match value {
            FloatValue::Binary32(bits) => ("f32", format!("0x{bits:08x}u32")),
            FloatValue::Binary64(bits) => ("f64", format!("0x{bits:016x}u64")),
        };
        CodeBlock::of(
            "%T::from_bits(%L)",
            (TypeName::qualified("::core::primitive", primitive), bits),
        )
    }

    fn file_extension(&self) -> &str {
        &self.extension
    }

    fn reserved_words(&self) -> &[&str] {
        RUST_RESERVED
    }

    fn render_string_literal(&self, s: &str) -> String {
        crate::lang::escape_double_quoted_string(s, "\\x00")
    }

    fn line_comment_prefix(&self) -> &str {
        "//"
    }

    fn escape_reserved(&self, name: &str) -> String {
        if self.reserved_words().contains(&name) {
            format!("r#{name}")
        } else {
            name.to_string()
        }
    }

    fn render_attribute(&self, text: &str) -> String {
        format!("#[{text}]")
    }

    fn indent_unit(&self) -> &str {
        &self.indent
    }

    fn render_statement_end(&self) -> Result<&str, crate::error::SigilStitchError> {
        Ok(";")
    }

    fn render_block_open(
        &self,
        _intent: crate::code_node::BlockIntent,
        _condition: &str,
    ) -> Result<&str, crate::error::SigilStitchError> {
        Ok(" {")
    }

    fn render_block_close(
        &self,
        _intent: crate::code_node::BlockIntent,
        _condition: &str,
    ) -> Result<&str, crate::error::SigilStitchError> {
        Ok("}")
    }

    fn render_branch_transition(
        &self,
        _intent: crate::code_node::BlockIntent,
        _condition: &str,
    ) -> Result<String, crate::error::SigilStitchError> {
        Ok("} ".to_string())
    }
}

const RUST_RECORD_DECLARATION_CAPABILITIES: &[TypeDeclarationCapability] = &[
    TypeDeclarationCapability::ParametricPolymorphism,
    TypeDeclarationCapability::BoundedPolymorphism,
    TypeDeclarationCapability::Attributes,
];
const RUST_RECORD_CAPABILITIES: &[TypeCapability] =
    &[TypeCapability::RecordFields, TypeCapability::Methods];
const RUST_CONTRACT_DECLARATION_CAPABILITIES: &[TypeDeclarationCapability] = &[
    TypeDeclarationCapability::ParametricPolymorphism,
    TypeDeclarationCapability::BoundedPolymorphism,
    TypeDeclarationCapability::Attributes,
];
const RUST_CONTRACT_CAPABILITIES: &[TypeCapability] = &[TypeCapability::Methods];
const RUST_TYPES: &[TypeKindCapabilityProfile] = &[
    TypeKindCapabilityProfile::new(
        TypeKind::Struct,
        RUST_RECORD_DECLARATION_CAPABILITIES,
        RUST_RECORD_CAPABILITIES,
    ),
    // Class is represented as a Rust struct plus an impl block.
    TypeKindCapabilityProfile::new(
        TypeKind::Class,
        RUST_RECORD_DECLARATION_CAPABILITIES,
        RUST_RECORD_CAPABILITIES,
    ),
    TypeKindCapabilityProfile::new(
        TypeKind::Trait,
        RUST_CONTRACT_DECLARATION_CAPABILITIES,
        RUST_CONTRACT_CAPABILITIES,
    ),
    // Interface is represented as a Rust trait.
    TypeKindCapabilityProfile::new(
        TypeKind::Interface,
        RUST_CONTRACT_DECLARATION_CAPABILITIES,
        RUST_CONTRACT_CAPABILITIES,
    ),
    TypeKindCapabilityProfile::new(
        TypeKind::Enum,
        &[
            TypeDeclarationCapability::ParametricPolymorphism,
            TypeDeclarationCapability::BoundedPolymorphism,
            TypeDeclarationCapability::Attributes,
        ],
        &[TypeCapability::Methods, TypeCapability::Variants],
    ),
    TypeKindCapabilityProfile::new(
        TypeKind::TypeAlias,
        &[TypeDeclarationCapability::ParametricPolymorphism],
        &[],
    ),
    TypeKindCapabilityProfile::new(
        TypeKind::Newtype,
        &[
            TypeDeclarationCapability::ParametricPolymorphism,
            TypeDeclarationCapability::BoundedPolymorphism,
            TypeDeclarationCapability::Attributes,
        ],
        &[],
    ),
];

const RUST_VARIANTS: &[VariantCapabilityProfile] = &[VariantCapabilityProfile::new(
    TypeKind::Enum,
    &[
        VariantCapability::Discriminant,
        VariantCapability::PositionalPayload,
        VariantCapability::RecordPayload,
        VariantCapability::Attributes,
    ],
)];
const RUST_CLOSED_SUM_DECLARATION_CAPABILITIES: &[TypeDeclarationCapability] = &[
    TypeDeclarationCapability::ParametricPolymorphism,
    TypeDeclarationCapability::BoundedPolymorphism,
    TypeDeclarationCapability::Attributes,
];
const RUST_CLOSED_SUM_FORMS: &[ClosedSumCaseForm] = &[
    ClosedSumCaseForm::Unit,
    ClosedSumCaseForm::PositionalPayload,
    ClosedSumCaseForm::RecordPayload,
];
const RUST_CLOSED_SUM: ClosedSumCapabilityProfile<'static> = ClosedSumCapabilityProfile::new(
    RUST_CLOSED_SUM_DECLARATION_CAPABILITIES,
    RUST_CLOSED_SUM_FORMS,
    true,
)
.with_record_fields(
    crate::lang::capability::FieldCapabilityProfile::new(
        crate::lang::capability::FieldContext::ClosedSumRecordPayload,
        crate::lang::field_lowering::rust::PAYLOAD_CAPABILITIES,
    )
    .with_required_capabilities(crate::lang::field_lowering::rust::REQUIRED),
);

const RUST_TOP_LEVEL_FUNCTION_CAPABILITIES: &[FunctionCapability] = &[
    // AsyncEffect = async fn
    FunctionCapability::AsyncEffect,
    // Attributes = attributes #[...]
    FunctionCapability::Attributes,
    // BoundedPolymorphism = trait bounds
    FunctionCapability::BoundedPolymorphism,
    // ExplicitReturns = function result type
    FunctionCapability::ExplicitReturns,
    FunctionCapability::TypedParameters,
    // ParametricPolymorphism = generic type parameters
    FunctionCapability::ParametricPolymorphism,
];
const RUST_MEMBER_FUNCTION_CAPABILITIES: &[FunctionCapability] =
    RUST_TOP_LEVEL_FUNCTION_CAPABILITIES;
const RUST_FUNCTIONS: &[FunctionCapabilityProfile] = &[
    FunctionCapabilityProfile::new(
        FunctionContext::TopLevel,
        FunctionForm::Function,
        RUST_TOP_LEVEL_FUNCTION_CAPABILITIES,
    )
    .with_required_capabilities(&[FunctionCapability::TypedParameters])
    .with_body_policy(FunctionBodyPolicy::Required),
    FunctionCapabilityProfile::new(
        FunctionContext::TopLevel,
        FunctionForm::Constructor,
        RUST_TOP_LEVEL_FUNCTION_CAPABILITIES,
    )
    .with_required_capabilities(&[FunctionCapability::TypedParameters])
    .with_body_policy(FunctionBodyPolicy::Required),
    FunctionCapabilityProfile::new(
        FunctionContext::Member,
        FunctionForm::Function,
        RUST_MEMBER_FUNCTION_CAPABILITIES,
    )
    .with_required_capabilities(&[FunctionCapability::TypedParameters])
    .with_body_policy(FunctionBodyPolicy::Required),
    FunctionCapabilityProfile::new(
        FunctionContext::Member,
        FunctionForm::Constructor,
        RUST_MEMBER_FUNCTION_CAPABILITIES,
    )
    .with_required_capabilities(&[FunctionCapability::TypedParameters])
    .with_body_policy(FunctionBodyPolicy::Required),
    FunctionCapabilityProfile::new(
        FunctionContext::InterfaceMember,
        FunctionForm::Function,
        RUST_MEMBER_FUNCTION_CAPABILITIES,
    )
    .with_required_capabilities(&[FunctionCapability::TypedParameters]),
    FunctionCapabilityProfile::new(
        FunctionContext::InterfaceMember,
        FunctionForm::Constructor,
        RUST_MEMBER_FUNCTION_CAPABILITIES,
    )
    .with_required_capabilities(&[FunctionCapability::TypedParameters]),
];

#[deny(deprecated)]
impl CodeLang for Rust {
    fn validate_function(
        &self,
        function: crate::lang::FunctionIntent<'_>,
    ) -> Result<(), SigilStitchError> {
        crate::lang::rust_function_lowering::validate_returns(self, function)?;
        crate::lang::rust_function_lowering::validate_generic_parameters(self, function)
    }
    fn validate_resolved_imports(
        &self,
        imports: &crate::import::ImportGroup,
    ) -> Result<(), crate::error::SigilStitchError> {
        if let Some(entry) = imports.entries().iter().find(|entry| {
            entry.is_side_effect && matches!(entry.module.as_str(), "crate" | "super" | "self")
        }) {
            return Err(ImportError::InvalidResolvedImports {
                language: self.file_extension().to_string(),
                reason: format!(
                    "Rust does not permit a bare `use {};` side-effect import",
                    entry.module
                ),
            }
            .into());
        }
        crate::lang::import_validation::validate_identifier_aliases(
            self,
            imports,
            is_valid_import_alias,
        )
    }
    fn capabilities(&self) -> LanguageCapabilities<'_> {
        LanguageCapabilities::strict()
            .with_types(RUST_TYPES)
            .with_functions(RUST_FUNCTIONS)
            .with_variants(RUST_VARIANTS)
            .with_closed_sum(RUST_CLOSED_SUM)
            .with_fields(crate::lang::field_lowering::rust::PROFILES)
    }

    fn validate_type(&self, type_: crate::lang::TypeIntent<'_>) -> Result<(), SigilStitchError> {
        crate::lang::type_lowering::rust::validate(self, type_)
    }

    fn validate_closed_sum(
        &self,
        closed_sum: crate::lang::ClosedSumIntent<'_>,
    ) -> Result<(), SigilStitchError> {
        crate::lang::closed_sum_lowering::rust::validate(self, closed_sum)
    }

    fn lower_type(
        &self,
        type_: crate::lang::ValidatedType<'_>,
    ) -> Result<Vec<CodeBlock>, SigilStitchError> {
        crate::lang::type_lowering::rust::lower(self, type_)
    }

    fn lower_closed_sum(
        &self,
        closed_sum: crate::lang::ValidatedClosedSum<'_>,
    ) -> Result<Vec<CodeBlock>, SigilStitchError> {
        crate::lang::closed_sum_lowering::rust::lower(self, closed_sum)
    }

    fn lower_function(
        &self,
        function: crate::spec::fun_spec::ValidatedFunction<'_>,
    ) -> Result<CodeBlock, SigilStitchError> {
        crate::lang::rust_function_lowering::lower(self, function)
    }

    fn validate_function_type_constraints(
        &self,
        function_name: &str,
        type_params: &[crate::spec::where_spec::GenericParamView<'_>],
        constraints: &[crate::spec::where_spec::WhereConstraint],
    ) -> Result<(), SigilStitchError> {
        for parameter in type_params {
            if parameter.is_lifetime() {
                if !is_valid_lifetime_parameter_name(parameter.name()) {
                    return Err(FunctionLoweringError::InvalidFunctionTypeParameter {
                        language: self.file_extension().to_string(),
                        function_name: function_name.to_string(),
                        parameter_name: parameter.name().to_string(),
                        reason:
                            "Rust lifetime parameters require a valid non-keyword declared name"
                                .to_string(),
                    }
                    .into());
                }
                if parameter
                    .bounds()
                    .iter()
                    .any(|bound| !is_valid_generic_lifetime_bound(bound, type_params))
                {
                    return Err(FunctionLoweringError::InvalidFunctionTypeParameter {
                        language: self.file_extension().to_string(),
                        function_name: function_name.to_string(),
                        parameter_name: parameter.name().to_string(),
                        reason: "Rust lifetime parameters accept only declared lifetime or 'static bounds"
                            .to_string(),
                    }.into());
                }
            } else if !crate::lang::type_lowering::is_identifier(parameter.name())
                || parameter.name().starts_with('\'')
                || self.reserved_words().contains(&parameter.name())
            {
                return Err(FunctionLoweringError::InvalidFunctionTypeParameter {
                    language: self.file_extension().to_string(),
                    function_name: function_name.to_string(),
                    parameter_name: parameter.name().to_string(),
                    reason: "Rust type parameters require an ordinary non-keyword identifier"
                        .to_string(),
                }
                .into());
            }
            if !parameter.context_bounds().is_empty() {
                return Err(FunctionLoweringError::InvalidFunctionTypeParameter {
                    language: self.file_extension().to_string(),
                    function_name: function_name.to_string(),
                    parameter_name: parameter.name().to_string(),
                    reason:
                        "Rust function type parameters do not support Scala-style context bounds"
                            .to_string(),
                }
                .into());
            }
        }
        for constraint in constraints {
            let subject = match classify_lifetime_subject(constraint.subject()) {
                LifetimeSubjectOutcome::Name(subject) => subject,
                LifetimeSubjectOutcome::NotLifetime => continue,
                LifetimeSubjectOutcome::InvalidShape => {
                    return Err(FunctionLoweringError::InvalidFunctionConstraintSubject {
                        language: self.file_extension().to_string(),
                        function_name: function_name.to_string(),
                        subject: format!("{:?}", constraint.subject()),
                    }
                    .into());
                }
            };
            if !type_params.iter().any(|parameter| {
                parameter.is_lifetime()
                    && parameter.name() == subject
                    && is_valid_lifetime_parameter_name(parameter.name())
            }) {
                return Err(FunctionLoweringError::InvalidFunctionConstraintSubject {
                    language: self.file_extension().to_string(),
                    function_name: function_name.to_string(),
                    subject: subject.to_string(),
                }
                .into());
            }
            if constraint
                .bounds()
                .iter()
                .any(|bound| !is_valid_generic_lifetime_bound(bound, type_params))
            {
                return Err(FunctionLoweringError::InvalidFunctionTypeParameter {
                    language: self.file_extension().to_string(),
                    function_name: function_name.to_string(),
                    parameter_name: subject.to_string(),
                    reason:
                        "Rust lifetime constraints accept only declared lifetime or 'static bounds"
                            .to_string(),
                }
                .into());
            }
        }
        Ok(())
    }

    fn validate_fields(
        &self,
        fields: crate::lang::FieldSequenceIntent<'_>,
    ) -> Result<(), crate::error::SigilStitchError> {
        crate::lang::field_lowering::rust::validate(self, fields)
    }

    fn collect_field_validation_errors(
        &self,
        fields: crate::lang::FieldSequenceIntent<'_>,
        errors: &mut Vec<SigilStitchError>,
    ) {
        crate::lang::field_lowering::rust::collect_validation_errors(self, fields, errors);
    }

    fn lower_fields(
        &self,
        fields: crate::lang::ValidatedFields<'_>,
    ) -> Result<CodeBlock, SigilStitchError> {
        crate::lang::field_lowering::rust::lower(self, fields)
    }

    fn lower_variants(
        &self,
        variants: crate::lang::ValidatedVariants<'_>,
    ) -> Result<crate::code_block::CodeBlock, crate::error::SigilStitchError> {
        crate::lang::variant_lowering::rust::lower(self, variants)
    }

    fn function_visibility_is_valid(
        &self,
        context: FunctionContext,
        _form: FunctionForm,
        _is_static: bool,
        visibility: Visibility,
    ) -> bool {
        match context {
            FunctionContext::TopLevel | FunctionContext::Member => {
                !matches!(visibility, Visibility::Protected)
            }
            FunctionContext::InterfaceMember => {
                matches!(visibility, Visibility::Inherited | Visibility::Public)
            }
            FunctionContext::ReceiverMethod => false,
        }
    }

    fn function_parameters_are_typed(
        &self,
        parameters: &[crate::spec::parameter_spec::ParameterSpec],
        context: FunctionContext,
        _form: FunctionForm,
    ) -> bool {
        parameters.iter().all(|parameter| {
            !parameter.param_type().is_empty()
                || (matches!(
                    context,
                    FunctionContext::Member | FunctionContext::InterfaceMember
                ) && matches!(
                    parameter.name(),
                    "self" | "mut self" | "&self" | "&mut self"
                ))
        })
    }

    fn render_imports(&self, imports: &ImportGroup) -> String {
        self.render_imports_with_width(imports, usize::MAX)
    }

    fn render_imports_with_width(&self, imports: &ImportGroup, width: usize) -> String {
        if imports.entries().is_empty() {
            return String::new();
        }

        let mut lines = Vec::new();

        // Handle side-effect and wildcard imports first.
        for entry in imports.entries() {
            if entry.is_wildcard {
                lines.push(format!("use {}::*;", entry.module));
            } else if entry.is_side_effect {
                lines.push(format!("use {};", entry.module));
            }
        }

        // Group named imports by crate origin: std/core first, then external, then self/super/crate.
        let mut std_imports: Vec<&ImportEntry> = Vec::new();
        let mut external_imports: Vec<&ImportEntry> = Vec::new();
        let mut crate_imports: Vec<&ImportEntry> = Vec::new();

        for entry in imports.entries() {
            if entry.is_side_effect || entry.is_wildcard {
                continue;
            }
            if entry.module.starts_with("std::")
                || entry.module.starts_with("core::")
                || entry.module == "std"
                || entry.module == "core"
            {
                std_imports.push(entry);
            } else if entry.module.starts_with("crate::")
                || entry.module.starts_with("super::")
                || entry.module.starts_with("self::")
                || entry.module == "crate"
                || entry.module == "super"
                || entry.module == "self"
            {
                crate_imports.push(entry);
            } else {
                external_imports.push(entry);
            }
        }

        if !std_imports.is_empty() {
            self.render_import_group(&std_imports, width, &mut lines);
        }
        if !external_imports.is_empty() {
            if !lines.is_empty() {
                lines.push(String::new());
            }
            self.render_import_group(&external_imports, width, &mut lines);
        }
        if !crate_imports.is_empty() {
            if !lines.is_empty() {
                lines.push(String::new());
            }
            self.render_import_group(&crate_imports, width, &mut lines);
        }

        lines.join("\n")
    }

    fn import_only_file_suffix(&self) -> &str {
        ""
    }

    fn render_doc_comment(&self, lines: &[&str]) -> String {
        lines
            .iter()
            .map(|line| {
                if line.is_empty() {
                    "///".to_string()
                } else {
                    format!("/// {line}")
                }
            })
            .collect::<Vec<_>>()
            .join("\n")
    }

    fn render_visibility(&self, vis: Visibility, ctx: DeclarationContext) -> &str {
        if ctx == DeclarationContext::InterfaceMember {
            return "";
        }
        match vis {
            Visibility::Inherited => "",
            Visibility::Public => "pub ",
            Visibility::PublicCrate => "pub(crate) ",
            Visibility::PublicSuper => "pub(super) ",
            // Rust has no private/protected keyword; absence of pub = private.
            Visibility::Private | Visibility::Protected => "",
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_file_extension() {
        let rs = Rust::new();
        assert_eq!(rs.file_extension(), "rs");
    }

    #[test]
    fn test_escape_reserved() {
        let rs = Rust::new();
        assert_eq!(rs.escape_reserved("type"), "r#type");
        assert_eq!(rs.escape_reserved("my_var"), "my_var");
        // 2024 edition: gen is reserved
        assert_eq!(rs.escape_reserved("gen"), "r#gen");
    }

    #[test]
    fn test_render_imports_grouped() {
        let rs = Rust::new();
        let imports = ImportGroup::from(vec![
            ImportEntry {
                module: "std::collections".into(),
                name: "HashMap".into(),
                alias: None,
                is_type_only: false,
                is_side_effect: false,
                is_wildcard: false,
            },
            ImportEntry {
                module: "std::collections".into(),
                name: "BTreeMap".into(),
                alias: None,
                is_type_only: false,
                is_side_effect: false,
                is_wildcard: false,
            },
            ImportEntry {
                module: "serde".into(),
                name: "Serialize".into(),
                alias: None,
                is_type_only: false,
                is_side_effect: false,
                is_wildcard: false,
            },
            ImportEntry {
                module: "crate::models".into(),
                name: "User".into(),
                alias: None,
                is_type_only: false,
                is_side_effect: false,
                is_wildcard: false,
            },
        ]);
        let output = rs.render_imports(&imports);
        let lines: Vec<&str> = output.lines().collect();
        // std group first
        assert_eq!(lines[0], "use std::collections::{BTreeMap, HashMap};");
        // blank line
        assert_eq!(lines[1], "");
        // external
        assert_eq!(lines[2], "use serde::Serialize;");
        // blank line
        assert_eq!(lines[3], "");
        // crate
        assert_eq!(lines[4], "use crate::models::User;");
    }

    #[test]
    fn test_render_imports_groups_bare_crate_super_self_with_crate_imports() {
        let rs = Rust::new();
        let imports = ImportGroup::from(vec![
            ImportEntry {
                module: "std".into(),
                name: "fmt".into(),
                alias: None,
                is_type_only: false,
                is_side_effect: false,
                is_wildcard: false,
            },
            ImportEntry {
                module: "serde".into(),
                name: "Serialize".into(),
                alias: None,
                is_type_only: false,
                is_side_effect: false,
                is_wildcard: false,
            },
            ImportEntry {
                module: "crate".into(),
                name: "Config".into(),
                alias: None,
                is_type_only: false,
                is_side_effect: false,
                is_wildcard: false,
            },
            ImportEntry {
                module: "super".into(),
                name: "Parent".into(),
                alias: None,
                is_type_only: false,
                is_side_effect: false,
                is_wildcard: false,
            },
            ImportEntry {
                module: "self".into(),
                name: "Local".into(),
                alias: None,
                is_type_only: false,
                is_side_effect: false,
                is_wildcard: false,
            },
            ImportEntry {
                module: "crate::models".into(),
                name: "User".into(),
                alias: None,
                is_type_only: false,
                is_side_effect: false,
                is_wildcard: false,
            },
        ]);
        assert_eq!(
            rs.render_imports(&imports),
            "use std::fmt;\n\nuse serde::Serialize;\n\nuse self::Local;\nuse super::Parent;\nuse crate::Config;\nuse crate::models::User;"
        );

        // Bare `use crate;`, `use super;`, `use self;` side-effect imports are invalid Rust.
        for bare_root in ["crate", "super", "self"] {
            let side_effect = ImportGroup::from(vec![ImportEntry {
                module: bare_root.into(),
                name: String::new(),
                alias: None,
                is_type_only: false,
                is_side_effect: true,
                is_wildcard: false,
            }]);
            assert!(
                matches!(
                    rs.validate_resolved_imports(&side_effect),
                    Err(SigilStitchError::Import {
                        source: crate::error::ImportError::InvalidResolvedImports { .. }
                    })
                ),
                "expected bare `use {bare_root};` to be rejected"
            );

            // Wildcard `use crate::*;` etc. remain valid.
            let wildcard = ImportGroup::from(vec![ImportEntry {
                module: bare_root.into(),
                name: String::new(),
                alias: None,
                is_type_only: false,
                is_side_effect: false,
                is_wildcard: true,
            }]);
            assert!(rs.validate_resolved_imports(&wildcard).is_ok());
        }
    }

    #[test]
    fn test_render_imports_with_alias() {
        let rs = Rust::new();
        let imports = ImportGroup::from(vec![ImportEntry {
            module: "models".into(),
            name: "User".into(),
            alias: Some("ModelsUser".into()),
            is_type_only: false,
            is_side_effect: false,
            is_wildcard: false,
        }]);
        let output = rs.render_imports(&imports);
        assert_eq!(output, "use models::User as ModelsUser;");
    }

    #[test]
    fn test_doc_comment() {
        let rs = Rust::new();
        let doc = rs.render_doc_comment(&["Get the user.", "", "Returns None if not found."]);
        assert!(doc.contains("/// Get the user."));
        assert!(doc.contains("///\n"));
        assert!(doc.contains("/// Returns None if not found."));
    }

    #[test]
    fn test_string_literal() {
        let rs = Rust::new();
        assert_eq!(rs.render_string_literal("hello"), "\"hello\"");
        assert_eq!(rs.render_string_literal("it\"s"), "\"it\\\"s\"");
        assert_eq!(
            rs.render_string_literal("a\nb\tc\rd\x000"),
            "\"a\\nb\\tc\\rd\\x000\""
        );
    }

    #[test]
    fn test_rust_builder_fluent() {
        let rs = Rust::new().with_indent("\t").with_extension("rsi");
        assert_eq!(rs.file_extension(), "rsi");
        assert_eq!(rs.indent_unit(), "\t");
    }
}
