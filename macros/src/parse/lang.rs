use proc_macro2::TokenStream;

/// Language identity for macro-level tokenizer decisions.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum MacroLang {
    Unaware,
    Bash,
    C,
    Cpp,
    CSharp,
    Dart,
    Go,
    Haskell,
    Java,
    JavaScript,
    Kotlin,
    Lua,
    OCaml,
    Php,
    Python,
    Ruby,
    Rust,
    Scala,
    Swift,
    TypeScript,
    Zsh,
}

impl MacroLang {
    pub(crate) fn parse(tokens: TokenStream) -> syn::Result<Self> {
        let path = syn::parse2::<syn::Path>(tokens)?;
        let Some(segment) = path.segments.last() else {
            return Ok(Self::Unaware);
        };
        Ok(match segment.ident.to_string().as_str() {
            "Bash" => Self::Bash,
            "C" => Self::C,
            "CSharp" => Self::CSharp,
            "Cpp" => Self::Cpp,
            "Dart" => Self::Dart,
            "Go" => Self::Go,
            "Haskell" => Self::Haskell,
            "Java" => Self::Java,
            "JavaScript" => Self::JavaScript,
            "Kotlin" => Self::Kotlin,
            "Lua" => Self::Lua,
            "OCaml" => Self::OCaml,
            "Php" => Self::Php,
            "Python" => Self::Python,
            "Ruby" => Self::Ruby,
            "Rust" => Self::Rust,
            "Scala" => Self::Scala,
            "Swift" => Self::Swift,
            "TypeScript" => Self::TypeScript,
            "Zsh" => Self::Zsh,
            _ => Self::Unaware,
        })
    }

    pub(crate) fn is_python(self) -> bool {
        matches!(self, Self::Python)
    }

    pub(crate) fn is_javascript(self) -> bool {
        matches!(self, Self::JavaScript)
    }

    pub(crate) fn is_typescript(self) -> bool {
        matches!(self, Self::TypeScript)
    }

    pub(crate) fn is_ecmascript(self) -> bool {
        matches!(self, Self::JavaScript | Self::TypeScript)
    }

    pub(crate) fn is_rust(self) -> bool {
        matches!(self, Self::Rust)
    }

    pub(crate) fn is_go(self) -> bool {
        matches!(self, Self::Go)
    }

    pub(crate) fn is_c(self) -> bool {
        matches!(self, Self::C)
    }

    pub(crate) fn is_cpp(self) -> bool {
        matches!(self, Self::Cpp)
    }

    pub(crate) fn is_csharp(self) -> bool {
        matches!(self, Self::CSharp)
    }

    pub(crate) fn is_dart(self) -> bool {
        matches!(self, Self::Dart)
    }

    pub(crate) fn is_java(self) -> bool {
        matches!(self, Self::Java)
    }

    pub(crate) fn is_lua(self) -> bool {
        matches!(self, Self::Lua)
    }

    pub(crate) fn is_ruby(self) -> bool {
        matches!(self, Self::Ruby)
    }

    pub(crate) fn is_php(self) -> bool {
        matches!(self, Self::Php)
    }

    pub(crate) fn is_ocaml(self) -> bool {
        matches!(self, Self::OCaml)
    }

    pub(crate) fn is_swift(self) -> bool {
        matches!(self, Self::Swift)
    }

    pub(crate) fn is_kotlin(self) -> bool {
        matches!(self, Self::Kotlin)
    }

    pub(crate) fn is_scala(self) -> bool {
        matches!(self, Self::Scala)
    }

    pub(crate) fn is_shell(self) -> bool {
        matches!(self, Self::Bash | Self::Zsh)
    }

    pub(crate) fn default_colon_is_space_before(self) -> bool {
        matches!(self, Self::OCaml | Self::Bash | Self::Zsh)
    }

    pub(crate) fn has_angle_generics(self) -> bool {
        !matches!(
            self,
            Self::Ruby
                | Self::Python
                | Self::Bash
                | Self::C
                | Self::Zsh
                | Self::OCaml
                | Self::Php
                | Self::Go
                | Self::Haskell
                | Self::JavaScript
                | Self::Lua
                | Self::Scala
        )
    }

    pub(crate) fn nullable_prefix_is_valid(self) -> bool {
        matches!(self, Self::Php | Self::OCaml)
    }

    pub(crate) fn has_postfix_star(self) -> bool {
        matches!(self, Self::C | Self::Cpp | Self::CSharp)
    }

    pub(crate) fn has_postfix_ampersand(self) -> bool {
        matches!(self, Self::Cpp)
    }

    pub(crate) fn has_postfix_question(self) -> bool {
        matches!(
            self,
            Self::CSharp | Self::Dart | Self::Kotlin | Self::Rust | Self::Swift | Self::TypeScript
        )
    }
}
