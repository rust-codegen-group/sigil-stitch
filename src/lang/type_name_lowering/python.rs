#![deny(deprecated)]

use crate::code_block::CodeBlock;
use crate::code_node::LayoutBreakMode;
use crate::error::SigilStitchError;
use crate::lang::python_layout;
use crate::spec::where_spec::{CallableParam, CallableParamPresence, TypeArgument};
use crate::type_name::TypeName;
use crate::type_name_lowering::structure::{
    concat, literal, name, qualified, string_literal, terminal,
};

fn generic_delimited(
    base: CodeBlock,
    params: Vec<CodeBlock>,
    open: &str,
    close: &str,
) -> CodeBlock {
    concat([
        base,
        python_layout::delimited(open, params, close, LayoutBreakMode::Space),
    ])
}

fn generic_wrap(wrapper: &str, params: Vec<CodeBlock>, open: &str, close: &str) -> CodeBlock {
    concat([
        literal(wrapper),
        python_layout::delimited(
            if open.is_empty() && !wrapper.is_empty() {
                " "
            } else {
                open
            },
            params,
            close,
            LayoutBreakMode::Space,
        ),
    ])
}

fn optional_infix(inner: CodeBlock, separator: &str, absent: &str) -> CodeBlock {
    python_layout::infix(vec![inner, literal(absent)], separator)
}

fn associated_dot(base: CodeBlock, member: &str) -> CodeBlock {
    concat([base, literal("."), name(member)])
}

fn unsupported(reason: &str) -> SigilStitchError {
    super::unsupported_type_name("py", reason)
}

fn typing(name: &str) -> CodeBlock {
    terminal(&TypeName::importable("typing", name))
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
        TypeName::Array(inner) => generic_wrap("list", vec![lower(inner)?], "[", "]"),
        TypeName::ReadonlyArray(_) => Err(unsupported(
            "Python has no builtin readonly-list type expression",
        ))?,
        TypeName::Application { base, arguments } => generic_delimited(
            lower(base)?,
            lower_application_arguments(arguments)?,
            "[",
            "]",
        ),
        TypeName::Union(members)
            if members
                .iter()
                .all(|member| matches!(member, TypeName::StringLiteral(_))) =>
        {
            concat([
                typing("Literal"),
                python_layout::delimited(
                    "[",
                    members
                        .iter()
                        .map(|member| match member {
                            TypeName::StringLiteral(value) => string_literal(value.clone()),
                            _ => unreachable!("guard accepts only direct string literals"),
                        })
                        .collect(),
                    "]",
                    LayoutBreakMode::Space,
                ),
            ])
        }
        TypeName::Union(members) => {
            python_layout::infix(members.iter().map(lower).collect::<Result<_, _>>()?, " | ")
        }
        TypeName::Intersection(_) => {
            Err(unsupported("Python has no intersection type expression"))?
        }
        TypeName::Pointer(_) => Err(unsupported("Python has no pointer type expression"))?,
        TypeName::Slice(_) => Err(unsupported("Python has no slice type expression"))?,
        TypeName::Map { key, value } => python_layout::delimited(
            "dict[",
            vec![lower(key)?, lower(value)?],
            "]",
            LayoutBreakMode::Space,
        ),
        TypeName::Optional(inner) => optional_infix(lower(inner)?, " | ", "None"),
        TypeName::Tuple(elements) if elements.is_empty() => literal("tuple[()]"),
        TypeName::Tuple(elements) => generic_wrap(
            "tuple",
            elements.iter().map(lower).collect::<Result<_, _>>()?,
            "[",
            "]",
        ),
        TypeName::Reference { .. } => Err(unsupported("Python has no reference type modifier"))?,
        TypeName::Callable {
            parameters,
            returns,
        } => concat([
            typing("Callable"),
            python_layout::delimited(
                "[",
                vec![
                    python_layout::delimited(
                        "[",
                        lower_callable_parameters(parameters)?,
                        "]",
                        LayoutBreakMode::Space,
                    ),
                    lower_callable_returns(returns)?,
                ],
                "]",
                LayoutBreakMode::Space,
            ),
        ]),
        TypeName::AssociatedType {
            base,
            qualifier: None,
            member,
        } => associated_dot(lower(base)?, member),
        TypeName::AssociatedType {
            qualifier: Some(_), ..
        } => Err(unsupported(
            "Python member types do not use a trait qualifier",
        ))?,
        TypeName::ImplTrait { .. } => Err(unsupported("Python has no impl-trait type expression"))?,
        TypeName::DynTrait { .. } => {
            Err(unsupported("Python has no dynamic-trait type expression"))?
        }
        TypeName::Wildcard { .. } => Err(unsupported("Python has no wildcard type expression"))?,
        TypeName::StringLiteral(value) => concat([
            typing("Literal"),
            python_layout::delimited(
                "[",
                vec![string_literal(value.clone())],
                "]",
                LayoutBreakMode::Space,
            ),
        ]),
        TypeName::IntegerLiteral(value) => concat([
            typing("Literal"),
            python_layout::delimited(
                "[",
                vec![literal(value.clone())],
                "]",
                LayoutBreakMode::Space,
            ),
        ]),
        TypeName::StructuralObject(_) => Err(unsupported(
            "structural object types are not supported by this language adapter",
        ))?,
    })
}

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

fn lower_callable_parameters(
    parameters: &[CallableParam],
) -> Result<Vec<CodeBlock>, SigilStitchError> {
    parameters
        .iter()
        .map(|parameter| match parameter {
            CallableParam::Single {
                name: None,
                type_name,
                presence: CallableParamPresence::Required,
            } => lower(type_name),
            CallableParam::Single { .. }
            | CallableParam::Repeated { .. }
            | CallableParam::Expansion { .. } => Err(unsupported(
                "this callable type cannot preserve labelled, optional, repeated, or expanded slots",
            )),
        })
        .collect()
}

fn lower_callable_returns(returns: &[TypeName]) -> Result<CodeBlock, SigilStitchError> {
    match returns {
        [] => Ok(literal("None")),
        [return_type] => lower(return_type),
        _ => Err(unsupported(
            "this language supports at most one callable return slot",
        )),
    }
}
