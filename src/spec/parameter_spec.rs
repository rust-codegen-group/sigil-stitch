//! Parameter specification for function/method signatures.

use crate::code_block::CodeBlock;
use crate::spec::annotation_spec::AnnotationSpec;
use crate::spec::modifiers::Visibility;
use crate::type_name::TypeName;

/// A single function parameter.
///
/// `ParameterSpec` models a named, typed parameter in a function signature.
/// It supports optional default values and variadic markers. For simple
/// parameters, use [`ParameterSpec::new()`]; for defaults or variadic,
/// use [`ParameterSpec::builder()`].
///
/// # Examples
///
/// ```
/// use sigil_stitch::prelude::*;
///
/// // Simple parameter:
/// let param = ParameterSpec::new("id", TypeName::primitive("string")).unwrap();
///
/// // Parameter with default value:
/// let default_val = CodeBlock::of("0", ()).unwrap();
/// let param = ParameterSpec::builder("count", TypeName::primitive("number"))
///     .default_value(default_val)
///     .build().unwrap();
/// ```
#[derive(Debug, Clone, serde::Serialize, serde::Deserialize)]
pub struct ParameterSpec {
    pub(crate) name: String,
    pub(crate) param_type: TypeName,
    pub(crate) default_value: Option<crate::code_block::CodeBlock>,
    pub(crate) is_variadic: bool,
    pub(crate) is_property: bool,
    pub(crate) is_mutable_property: bool,
    /// Raw metadata attached to storage promoted by this parameter.
    #[serde(default)]
    pub(crate) storage_annotations: Vec<CodeBlock>,
    /// Structured metadata attached to storage promoted by this parameter.
    #[serde(default)]
    pub(crate) storage_annotation_specs: Vec<AnnotationSpec>,
    /// Accessibility of storage promoted by this parameter.
    #[serde(default)]
    pub(crate) storage_visibility: Visibility,
}

impl ParameterSpec {
    /// Create a new builder for a parameter with the given name and type.
    pub fn builder(name: &str, param_type: TypeName) -> ParameterSpecBuilder {
        ParameterSpecBuilder {
            name: name.to_string(),
            param_type,
            default_value: None,
            is_variadic: false,
            is_property: false,
            is_mutable_property: false,
            storage_annotations: Vec::new(),
            storage_annotation_specs: Vec::new(),
            storage_visibility: Visibility::default(),
        }
    }

    /// Convenience constructor for a simple parameter (name + type, no frills).
    pub fn new(name: &str, param_type: TypeName) -> Result<Self, crate::error::SigilStitchError> {
        Self::builder(name, param_type).build()
    }

    /// Infallible convenience constructor for a simple parameter.
    ///
    /// # Panics
    ///
    /// Panics if `name` is empty.
    pub fn of(name: &str, param_type: TypeName) -> Self {
        Self::new(name, param_type).expect("ParameterSpec name must not be empty")
    }

    /// Return the parameter name.
    pub fn name(&self) -> &str {
        &self.name
    }

    /// Return the parameter type.
    pub fn param_type(&self) -> &TypeName {
        &self.param_type
    }

    /// Return the default-value expression, when present.
    pub fn default_value(&self) -> Option<&crate::code_block::CodeBlock> {
        self.default_value.as_ref()
    }

    /// Whether this is a variadic parameter.
    pub fn is_variadic(&self) -> bool {
        self.is_variadic
    }

    /// Whether this parameter promotes an immutable constructor property.
    pub fn is_property(&self) -> bool {
        self.is_property
    }

    /// Whether this parameter promotes a mutable constructor property.
    pub fn is_mutable_property(&self) -> bool {
        self.is_mutable_property
    }

    /// Return opaque metadata blocks attached to promoted storage.
    pub fn storage_annotations(&self) -> &[CodeBlock] {
        &self.storage_annotations
    }

    /// Return structured metadata declarations attached to promoted storage.
    pub fn storage_annotation_specs(&self) -> &[AnnotationSpec] {
        &self.storage_annotation_specs
    }

    /// Whether this parameter requests metadata on promoted storage.
    pub(crate) fn has_storage_annotations(&self) -> bool {
        !self.storage_annotations.is_empty() || !self.storage_annotation_specs.is_empty()
    }

    /// Return the requested accessibility of promoted storage.
    ///
    /// This governs the visibility of the promoted property's accessor, not the
    /// visibility of the value itself. It is meaningful only when the parameter
    /// promotes immutable or mutable property storage.
    pub fn storage_visibility(&self) -> Visibility {
        self.storage_visibility
    }

    /// Whether this parameter requests an explicit accessibility on promoted
    /// storage.
    pub(crate) fn has_storage_visibility(&self) -> bool {
        self.storage_visibility != Visibility::default()
    }
}

/// Builder for [`ParameterSpec`].
#[derive(Debug)]
pub struct ParameterSpecBuilder {
    name: String,
    param_type: TypeName,
    default_value: Option<crate::code_block::CodeBlock>,
    is_variadic: bool,
    is_property: bool,
    is_mutable_property: bool,
    storage_annotations: Vec<CodeBlock>,
    storage_annotation_specs: Vec<AnnotationSpec>,
    storage_visibility: Visibility,
}

impl ParameterSpecBuilder {
    /// Set the default value for this parameter.
    pub fn default_value(mut self, value: crate::code_block::CodeBlock) -> Self {
        self.default_value = Some(value);
        self
    }

    /// Mark this parameter as variadic.
    pub fn variadic(mut self) -> Self {
        self.is_variadic = true;
        self
    }

    /// Mark this parameter as a readonly property declaration.
    ///
    /// When emitting, prepends the language's readonly constructor-property
    /// keyword (for example, `val` in Kotlin). Used for constructor parameters
    /// that declare properties. This marker is mutually exclusive with
    /// [`Self::is_mutable_property`]; strict built-in adapters reject both on
    /// the same parameter.
    pub fn is_property(mut self) -> Self {
        self.is_property = true;
        self
    }

    /// Mark this parameter as a mutable property declaration.
    ///
    /// When emitting, prepends the language's mutable constructor-property
    /// keyword (for example, `var` in Kotlin or `public` in TypeScript). Used
    /// for constructor parameters that declare mutable properties. This
    /// marker is mutually exclusive with [`Self::is_property`]; strict
    /// built-in adapters reject both on the same parameter.
    pub fn is_mutable_property(mut self) -> Self {
        self.is_mutable_property = true;
        self
    }

    /// Add a raw metadata block for storage promoted by this parameter.
    ///
    /// The block is target-specific source and is emitted exactly as supplied
    /// by the selected language adapter. Use [`Self::annotate_storage`] for
    /// structured, import-aware metadata.
    pub fn storage_annotation(mut self, annotation: CodeBlock) -> Self {
        self.storage_annotations.push(annotation);
        self
    }

    /// Add structured metadata for storage promoted by this parameter.
    pub fn annotate_storage(mut self, annotation: AnnotationSpec) -> Self {
        self.storage_annotation_specs.push(annotation);
        self
    }

    /// Set the accessibility of storage promoted by this parameter.
    ///
    /// The visibility applies to the promoted property (for example Kotlin's
    /// `private val`), not to the type declaration or a separately declared
    /// field. It is only meaningful together with [`Self::is_property`] or
    /// [`Self::is_mutable_property`]; languages reject a promoted-storage
    /// visibility on a parameter that does not request promotion. The default,
    /// [`Visibility::Inherited`], emits no modifier.
    pub fn storage_visibility(mut self, visibility: Visibility) -> Self {
        self.storage_visibility = visibility;
        self
    }

    /// Build the [`ParameterSpec`].
    ///
    /// # Errors
    ///
    /// Returns [`SigilStitchError::EmptyName`](crate::error::SigilStitchError::EmptyName) if `name` is empty.
    pub fn build(self) -> Result<ParameterSpec, crate::error::SigilStitchError> {
        snafu::ensure!(
            !self.name.is_empty(),
            crate::error::EmptyNameSnafu {
                builder: "ParameterSpecBuilder",
            }
        );
        Ok(ParameterSpec {
            name: self.name,
            param_type: self.param_type,
            default_value: self.default_value,
            is_variadic: self.is_variadic,
            is_property: self.is_property,
            is_mutable_property: self.is_mutable_property,
            storage_annotations: self.storage_annotations,
            storage_annotation_specs: self.storage_annotation_specs,
            storage_visibility: self.storage_visibility,
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::lang::typescript::TypeScript;
    use crate::spec::fun_spec::FunSpec;
    use crate::spec::modifiers::{DeclarationContext, TypeKind};
    use crate::spec::type_spec::TypeSpec;

    fn emit_param(spec: ParameterSpec) -> String {
        let lang = TypeScript::new();
        let block = FunSpec::builder("run")
            .add_param(spec)
            .body(CodeBlock::of("return;", ()).unwrap())
            .build()
            .unwrap()
            .emit(&lang, DeclarationContext::TopLevel)
            .unwrap();
        let imports = crate::import::ImportGroup::new();
        let renderer = crate::code_renderer::CodeRenderer::new(&lang, &imports, 80);
        renderer.render(&block).unwrap()
    }

    #[test]
    fn test_simple_param() {
        let param = ParameterSpec::new("id", TypeName::primitive("string")).unwrap();
        let output = emit_param(param);
        assert!(output.contains("function run(id: string)"), "{output}");
    }

    #[test]
    fn test_variadic_param() {
        let param = ParameterSpec::builder("args", TypeName::array(TypeName::primitive("string")))
            .variadic()
            .build()
            .unwrap();
        let output = emit_param(param);
        assert!(
            output.contains("function run(...args: string[])"),
            "{output}"
        );
    }

    #[test]
    fn test_param_with_default() {
        let default = CodeBlock::of("0", ()).unwrap();
        let param = ParameterSpec::builder("count", TypeName::primitive("number"))
            .default_value(default)
            .build()
            .unwrap();
        let output = emit_param(param);
        assert!(
            output.contains("function run(count: number = 0)"),
            "{output}"
        );
    }

    #[test]
    fn test_param_with_line_terminated_default_composes_inline() {
        let mut default = CodeBlock::builder();
        default.add("0", ());
        default.add_line();
        let param = ParameterSpec::builder("count", TypeName::primitive("number"))
            .default_value(default.build().unwrap())
            .build()
            .unwrap();

        let output = emit_param(param);
        assert!(
            output.contains("function run(count: number = 0)"),
            "{output}"
        );
    }

    #[test]
    fn test_build_empty_name_errors() {
        let result = ParameterSpec::builder("", TypeName::primitive("string")).build();
        assert!(result.is_err());
        assert!(
            result
                .unwrap_err()
                .to_string()
                .contains("'name' must not be empty")
        );
    }

    fn emit_constructor(parameter: ParameterSpec) -> String {
        let kt = crate::lang::kotlin::Kotlin::new();
        let blocks = TypeSpec::builder("Record", TypeKind::Class)
            .add_primary_constructor_param(parameter)
            .build()
            .unwrap()
            .emit(&kt)
            .unwrap();
        let imports = crate::import::ImportGroup::new();
        crate::code_renderer::CodeRenderer::new(&kt, &imports, 80)
            .render(&blocks[0])
            .unwrap()
    }

    #[test]
    fn test_property_param_kotlin() {
        let param = ParameterSpec::builder("name", TypeName::primitive("String"))
            .is_property()
            .build()
            .unwrap();
        assert!(emit_constructor(param).contains("val name: String"));
    }

    #[test]
    fn test_mutable_property_param_kotlin() {
        let param = ParameterSpec::builder("name", TypeName::primitive("String"))
            .is_mutable_property()
            .build()
            .unwrap();
        assert!(emit_constructor(param).contains("var name: String"));
    }
}
