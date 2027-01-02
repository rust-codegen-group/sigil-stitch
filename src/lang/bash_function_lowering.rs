//! Bash-owned function declaration grammar.

#![deny(deprecated)]

use crate::code_block::CodeBlock;
use crate::error::SigilStitchError;
use crate::lang::bash::Bash;
use crate::lang::shell_layout;
use crate::spec::fun_spec::ValidatedFunction;

pub(crate) fn lower(
    lang: &Bash,
    function: ValidatedFunction<'_>,
) -> Result<CodeBlock, SigilStitchError> {
    shell_layout::lower_function(lang, function)
}
