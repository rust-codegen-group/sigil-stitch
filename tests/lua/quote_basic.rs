use sigil_stitch::code_block::CodeBlock;
use sigil_stitch::lang::lua::Lua;
use sigil_stitch::prelude::*;
use sigil_stitch::spec::file_spec::FileSpec;

use super::golden;

fn render(block: &CodeBlock) -> String {
    FileSpec::builder_with("test.lua", Lua::new())
        .add_code(block.clone())
        .build()
        .unwrap()
        .render(80)
        .unwrap()
}

#[test]
fn test_basic() {
    crate::shared::run_basic_test::<super::quote_suite::LuaSuite>();
}

#[test]
fn test_function() {
    let block = sigil_quote!(Lua {
        function greet(name) {
            return "Hello, "..name
        }
    })
    .unwrap();
    let output = render(&block);
    assert!(
        output.contains("return \"Hello, \" .. name\n"),
        "concat operator must be spaced: {output}"
    );
    golden::assert_golden("lua/macro_function.lua", &output);
}

#[test]
fn test_table() {
    let block = sigil_quote!(Lua {
        local user = {
            name = $S("Bob"),
            age = 42,
        }
        print(user.name)
    })
    .unwrap();
    let output = render(&block);
    assert!(
        output.contains("local user = {\n  name = \"Bob\",\n  age = 42,\n}\n"),
        "multiline table with trailing comma must stay expanded: {output}"
    );
    golden::assert_golden("lua/macro_table.lua", &output);
}
