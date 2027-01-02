use sigil_stitch::lang::ruby::Ruby;
use sigil_stitch::prelude::*;
use sigil_stitch::spec::modifiers::{TypeKind, Visibility};

fn param(name: &str) -> ParameterSpec {
    ParameterSpec::new(name, TypeName::primitive("")).unwrap()
}

fn default_param(name: &str, default_expr: &str) -> ParameterSpec {
    ParameterSpec::builder(name, TypeName::primitive(""))
        .default_value(CodeBlock::of(default_expr, ()).unwrap())
        .build()
        .unwrap()
}

fn stmt_body(statement: &str) -> CodeBlock {
    let mut body = CodeBlock::builder();
    body.add_statement("%L", statement);
    body.build().unwrap()
}

#[test]
fn fun_spec_type_spec_variants_and_imports_across_widths_and_indents() {
    let import_only = FileSpec::builder_with("imports.rb", Ruby::new())
        .add_import(ImportSpec::side_effect("json"))
        .add_import(ImportSpec::side_effect("net/http"))
        .build()
        .unwrap();
    assert_eq!(
        import_only.render(80).unwrap(),
        "require \"json\"\nrequire \"net/http\"\n"
    );

    let zero_param = FunSpec::builder("work")
        .doc("Runs work.")
        .body(stmt_body("42"))
        .build()
        .unwrap();
    assert_eq!(
        FileSpec::builder_with("zero.rb", Ruby::new())
            .add_function(zero_param)
            .build()
            .unwrap()
            .render(80)
            .unwrap(),
        "# Runs work.\ndef work\n  42\nend\n"
    );

    let func = FunSpec::builder("process_request")
        .doc("Processes a Ruby request.")
        .add_param(param("very_long_first_param"))
        .add_param(default_param("very_long_second_param", "default_value"))
        .add_param(param("end"))
        .suffix("# tail")
        .body(stmt_body("very_long_first_param"))
        .build()
        .unwrap();

    for (lang, indent) in [
        (Ruby::new(), "  "),
        (Ruby::new().with_indent("    "), "    "),
        (Ruby::new().with_indent("\t"), "\t"),
    ] {
        let narrow = FileSpec::builder_with("fn.rb", lang.clone())
            .add_function(func.clone())
            .build()
            .unwrap()
            .render(40)
            .unwrap();
        assert_eq!(
            narrow,
            format!(
                "# Processes a Ruby request.\n\
                 def process_request(\n\
                 {indent}very_long_first_param,\n\
                 {indent}very_long_second_param = default_value,\n\
                 {indent}end_\n\
                 ) # tail\n\
                 {indent}very_long_first_param\n\
                 end\n"
            )
        );
    }

    let wide_fn = FileSpec::builder_with("fn.rb", Ruby::new())
        .add_function(func)
        .build()
        .unwrap()
        .render(120)
        .unwrap();
    assert_eq!(
        wide_fn,
        concat!(
            "# Processes a Ruby request.\n",
            "def process_request(very_long_first_param, very_long_second_param = default_value, end_) # tail\n",
            "  very_long_first_param\n",
            "end\n",
        )
    );

    let short_with_long_comment = FunSpec::builder("pair")
        .add_param(param("a"))
        .add_param(param("b"))
        .suffix("# very long trailing comment exceeding forty columns in total")
        .body(stmt_body("a + b"))
        .build()
        .unwrap();
    assert_eq!(
        FileSpec::builder_with("short.rb", Ruby::new())
            .add_function(short_with_long_comment)
            .build()
            .unwrap()
            .render(40)
            .unwrap(),
        "def pair(a, b) # very long trailing comment exceeding forty columns in total\n  a + b\nend\n"
    );

    let non_comment_suffix = FunSpec::builder("raw")
        .add_param(param("a"))
        .suffix("; nil")
        .body(stmt_body("a"))
        .build()
        .unwrap();
    assert_eq!(
        FileSpec::builder_with("raw.rb", Ruby::new())
            .add_function(non_comment_suffix)
            .build()
            .unwrap()
            .render(80)
            .unwrap(),
        "def raw(a) ; nil\n  a\nend\n"
    );

    let empty_body = FunSpec::builder("empty")
        .body(CodeBlock::builder().build().unwrap())
        .build()
        .unwrap();
    assert_eq!(
        FileSpec::builder_with("empty_fn.rb", Ruby::new())
            .add_function(empty_body)
            .build()
            .unwrap()
            .render(80)
            .unwrap(),
        "def empty\nend\n"
    );

    let empty_module = TypeSpec::builder("EmptyModule", TypeKind::Trait)
        .build()
        .unwrap();
    assert_eq!(
        FileSpec::builder_with("empty_mod.rb", Ruby::new())
            .add_type(empty_module)
            .build()
            .unwrap()
            .render(80)
            .unwrap(),
        "module EmptyModule\nend\n"
    );

    let cls = TypeSpec::builder("Service", TypeKind::Class)
        .doc("Service class.")
        .extends(TypeName::primitive("BaseService"))
        .add_method(
            FunSpec::builder("open_method")
                .body(stmt_body("1"))
                .build()
                .unwrap(),
        )
        .add_method(
            FunSpec::builder("secret_method")
                .visibility(Visibility::Private)
                .doc("Secret helper.")
                .body(stmt_body("2"))
                .build()
                .unwrap(),
        )
        .extra_member(CodeBlock::of("attr_reader :x\n", ()).unwrap())
        .build()
        .unwrap();
    assert_eq!(
        FileSpec::builder_with("service.rb", Ruby::new())
            .add_type(cls)
            .build()
            .unwrap()
            .render(80)
            .unwrap(),
        concat!(
            "# Service class.\n",
            "class Service < BaseService\n",
            "  def open_method\n",
            "    1\n",
            "  end\n",
            "\n",
            "  private\n",
            "  # Secret helper.\n",
            "  def secret_method\n",
            "    2\n",
            "  end\n",
            "\n",
            "  attr_reader :x\n",
            "end\n",
        )
    );

    let cfg_enum = TypeSpec::builder("Defaults", TypeKind::Enum)
        .add_variant(
            EnumVariantSpec::builder("OPTIONS")
                .doc("Default options.")
                .discriminant(
                    sigil_quote!(Ruby {
                        {host: $S("localhost"), port: 8080, debug: true}
                    })
                    .unwrap(),
                )
                .build()
                .unwrap(),
        )
        .extra_member(CodeBlock::of("attr_reader :code\n", ()).unwrap())
        .build()
        .unwrap();
    let cfg_file = FileSpec::builder_with("defaults.rb", Ruby::new())
        .add_type(cfg_enum)
        .build()
        .unwrap();
    assert_eq!(
        cfg_file.render(80).unwrap(),
        "class Defaults\n  # Default options.\n  OPTIONS = {host: \"localhost\", port: 8080, debug: true}\n\n  attr_reader :code\nend\n"
    );
    assert_eq!(
        cfg_file.render(40).unwrap(),
        "class Defaults\n  # Default options.\n  OPTIONS = {\n    host: \"localhost\",\n    port: 8080,\n    debug: true\n  }\n\n  attr_reader :code\nend\n"
    );
}

#[test]
fn quoted_ruby_groups_wrap_consistently_across_40_60_80_and_120_columns() {
    let items = ["very_long_first_item", "very_long_second_item"];
    let block = sigil_quote!(Ruby {
        empty_arr = []
        empty_hash = {}
        config = {host: $S("localhost"), port: 8080, debug: true}
        list = [first_entry_name, second_entry_name, third_entry_name]
        result = invoke(first_argument_name, second_argument_name, third_argument_name)
        nested = create_client({host: $S("localhost"), port: 8080, debug: true})
        cell = matrix[first_row_index, second_col_index, third_depth_index]
        fn = -> (first_param_name, second_param_name, third_param_name) { first_param_name }
        for_arr = [$for(item in &items; separator = ", ", trailing = true) { $N(*item) }]
        for_hash = {$for(item in &items; separator = ", ", trailing = true) { $N(*item): 1 }}
        for_call = call($for(item in &items; separator = ", ", trailing = true) { $N(*item) })
        explicit_hash = {
            host: $S("localhost"),
            port: 8080
        }
        explicit_arr = [
            1,
            2
        ]
        def long_setter=(first_setter_param_name, second_setter_param_name) {
            @val = first_setter_param_name
        }
    })
    .unwrap();

    let file = FileSpec::builder_with("widths.rb", Ruby::new())
        .add_code(block)
        .build()
        .unwrap();

    let w120 = file.render(120).unwrap();
    let w80 = file.render(80).unwrap();
    let w60 = file.render(60).unwrap();
    let w40 = file.render(40).unwrap();

    // At 120 columns, every single-line group fits flat without trailing commas.
    assert!(w120.contains("empty_arr = []\n"), "{w120}");
    assert!(w120.contains("empty_hash = {}\n"), "{w120}");
    assert!(
        w120.contains("config = {host: \"localhost\", port: 8080, debug: true}\n"),
        "{w120}"
    );
    assert!(
        w120.contains(
            "result = invoke(first_argument_name, second_argument_name, third_argument_name)\n"
        ),
        "{w120}"
    );
    assert!(
        w120.contains("nested = create_client({host: \"localhost\", port: 8080, debug: true})\n"),
        "{w120}"
    );
    assert!(
        w120.contains(
            "fn = -> (first_param_name, second_param_name, third_param_name) { first_param_name }\n"
        ),
        "{w120}"
    );
    // Explicit multiline hashes and arrays remain multiline even at width 120.
    assert!(
        w120.contains("explicit_hash = {\n  host: \"localhost\",\n  port: 8080\n}\n"),
        "{w120}"
    );
    assert!(w120.contains("explicit_arr = [\n  1,\n  2\n]\n"), "{w120}");

    // At 80 columns, `nested` (72 chars) fits flat while `fn` (84 chars) wraps its lambda params.
    assert!(
        w80.contains("nested = create_client({host: \"localhost\", port: 8080, debug: true})\n"),
        "{w80}"
    );
    assert!(
        w80.contains(
            "fn = -> (\n  first_param_name,\n  second_param_name,\n  third_param_name\n) { first_param_name }\n"
        ),
        "{w80}"
    );

    // At 60 columns, `nested` breaks outer `(...)` while keeping its inner hash flat on line 2!
    assert!(
        w60.contains(
            "nested = create_client(\n  {host: \"localhost\", port: 8080, debug: true}\n)\n"
        ),
        "{w60}"
    );
    assert!(
        w60.contains(
            "list = [\n  first_entry_name,\n  second_entry_name,\n  third_entry_name\n]\n"
        ),
        "{w60}"
    );
    assert!(
        w60.contains(
            "cell = matrix[\n  first_row_index,\n  second_col_index,\n  third_depth_index\n]\n"
        ),
        "{w60}"
    );

    // At 40 columns, both outer `(...)` and inner `{...}` break, and `$for` loops never emit trailing commas.
    assert!(
        w40.contains(
            "nested = create_client(\n  {\n    host: \"localhost\",\n    port: 8080,\n    debug: true\n  }\n)\n"
        ),
        "{w40}"
    );
    assert!(
        w40.contains("config = {\n  host: \"localhost\",\n  port: 8080,\n  debug: true\n}\n"),
        "{w40}"
    );
    assert!(
        w40.contains("for_arr = [\n  very_long_first_item,\n  very_long_second_item\n]\n"),
        "arrays must omit trailing commas:\n{w40}"
    );
    assert!(
        w40.contains("for_hash = {\n  very_long_first_item: 1,\n  very_long_second_item: 1\n}\n"),
        "hashes must omit trailing commas:\n{w40}"
    );
    assert!(
        w40.contains("for_call = call(\n  very_long_first_item,\n  very_long_second_item\n)\n"),
        "calls must omit trailing commas:\n{w40}"
    );
    assert!(
        w120.contains(
            "def long_setter=(first_setter_param_name, second_setter_param_name)\n  @val = first_setter_param_name\nend\n"
        ),
        "{w120}"
    );
    assert!(
        w40.contains(
            "def long_setter=(\n  first_setter_param_name,\n  second_setter_param_name\n)\n  @val = first_setter_param_name\nend\n"
        ),
        "{w40}"
    );
}

#[test]
fn quoted_ruby_spacing_operators_control_flow_and_inline_comments() {
    let val = "user_name";
    let block = sigil_quote!(Ruby {
        $comment("Operators and spacing")
        a = x.empty?
        b = items.include?(x)
        c = x.empty? && status == :ok
        d = defined?(x)
        e = s =~ pat
        f = s !~ pat
        g = ~x
        h = user&.name
        i = foo()&.bar
        j = ::Foo
        k = ::Net::HTTP
        r1 = 0..5
        r2 = 0...5
        r3 = 1..-1
        r4 = ..10
        r5 = ...10
        kv = {key:$N(val), other:1}
        kw1 = a and -b
        kw2 = a or -b
        kw3 = not -x
        kw4 = a and(b)
        kw5 = a or(b)
        blk1 = items.map { |x| x * 2 }
        blk2 = items.map { |x| x | 1 }
        blk3 = items.map {}
        blk4 = items.any? { |x| x > 0 }
        blk5 = items.map { |x; tmp| tmp = x }
        blk6 = items.map { |x| {val: x} }
        blk7 = items.sort! { |a, b| a <=> b }
        splat_hash = foo(**{a: 1})
        not_hash = !{a: 1}
        sum_hash = {a: 1} + {b: 2}
        endless_range = (1..)
        bitwise = lhs | rhs
        compact_t = flag?yes_v:no_v
        kw_hash = {
            class: $S("btn"),
            for: $S("email"),
            next: 2,
            begin: 0,
            end: 10,
            if: true
        }
        diff = items.map { |x| x } - other
        lam1 = ->(x) { x + 1 }
        lam2 = -> { 42 }
        sym_proc = users.map(&:to_s)
        sym_proc_interp = users.map(&:$N(val))
        semi_hash = {host: $S("localhost")};
        if ready { start };
        items.map { |x|
            x * 2
        }
        items.each { |x| a = x + 1; puts(a) };
        inc_multi = -> (x) {
            x + 1
        }
        ans_multi = -> {
            42
        }
        def name=(value) {
            @name = value
        }
        def []=(k, v) {
            @data[k] = v
        }
        def [](k) {
            @data[k]
        }
        def bare_kw_hash {
            {class: $S("btn"), for: $S("email")}
        }
        assigned_if = if ready { 1 } else { 2 }
        assigned_unless = unless ready { 1 } else { 2 }
        assigned_begin ||= begin { work } rescue { nil }
        assigned_case = case x {
            when 0
                $S("zero")
            else
                $S("other")
        }
        if {a: 1}.key?(k) {
            1
        } elsif items.any? { |x| x > 0 } {
            2
        } elsif cfg == {host: $S("localhost")} {
            3
        } elsif {b: 2}.key?(k) {
            4
        } else {
            5
        }
        if items.map { 1 }.any? { start }
        res = invoke(first_arg, second_arg) $comment("trailing comment exceeding forty columns total")
        cfg = {host: $S("localhost"), $comment("primary") port: 8080}
        cfg2 = {host: $S("localhost") $comment("primary"), port: 8080}
        arr = [first_item, $comment("first") second_item]
        call_a = invoke(first_arg, $comment("first") second_arg)
        call_b = invoke(first_arg $comment("first"), second_arg)
        if items.any? { |x| x > 0 } $comment("non-empty") {
            start
        } elsif fallback $comment("retry") {
            retry_now
        } else $comment("otherwise") {
            stop
        }
        case x {
            when ..10
                $S("small")
            in {host: h}
                h
            else
                $S("other")
        }
        begin {
            work
        } rescue StandardError => e {
            handle(e)
        } else {
            ok
        } ensure {
            cleanup
        }
        def run {
            work
        } rescue => e {
            handle(e)
        } ensure {
            cleanup
        }
        class Box {
            work
        } rescue => e {
            handle(e)
        }
        module Helpers {
            work
        } ensure {
            cleanup
        }
        items.each do |item| {
            process(item)
        } rescue StandardError => e {
            handle(e)
        } ensure {
            cleanup
        }
    })
    .unwrap();

    let rendered = FileSpec::builder_with("syntax.rb", Ruby::new())
        .add_code(block)
        .build()
        .unwrap()
        .render(40)
        .unwrap();

    assert!(rendered.contains("# Operators and spacing\n"), "{rendered}");
    assert!(rendered.contains("a = x.empty?\n"), "{rendered}");
    assert!(rendered.contains("b = items.include?(x)\n"), "{rendered}");
    assert!(
        rendered.contains("c = x.empty? && status == :ok\n"),
        "{rendered}"
    );
    assert!(rendered.contains("d = defined?(x)\n"), "{rendered}");
    assert!(rendered.contains("e = s =~ pat\n"), "{rendered}");
    assert!(rendered.contains("f = s !~ pat\n"), "{rendered}");
    assert!(rendered.contains("g = ~x\n"), "{rendered}");
    assert!(rendered.contains("h = user&.name\n"), "{rendered}");
    assert!(rendered.contains("i = foo()&.bar\n"), "{rendered}");
    assert!(rendered.contains("j = ::Foo\n"), "{rendered}");
    assert!(rendered.contains("k = ::Net::HTTP\n"), "{rendered}");
    assert!(rendered.contains("r1 = 0..5\n"), "{rendered}");
    assert!(rendered.contains("r2 = 0...5\n"), "{rendered}");
    assert!(rendered.contains("r3 = 1..-1\n"), "{rendered}");
    assert!(rendered.contains("r4 = ..10\n"), "{rendered}");
    assert!(rendered.contains("r5 = ...10\n"), "{rendered}");
    assert!(
        rendered.contains("kv = {key: user_name, other: 1}\n"),
        "{rendered}"
    );
    assert!(rendered.contains("kw1 = a and -b\n"), "{rendered}");
    assert!(rendered.contains("kw2 = a or -b\n"), "{rendered}");
    assert!(rendered.contains("kw3 = not -x\n"), "{rendered}");
    assert!(rendered.contains("kw4 = a and (b)\n"), "{rendered}");
    assert!(rendered.contains("kw5 = a or (b)\n"), "{rendered}");
    assert!(
        rendered.contains("blk1 = items.map { |x| x * 2 }\n"),
        "{rendered}"
    );
    assert!(
        rendered.contains("blk2 = items.map { |x| x | 1 }\n"),
        "{rendered}"
    );
    assert!(rendered.contains("blk3 = items.map { }\n"), "{rendered}");
    assert!(
        rendered.contains("blk4 = items.any? { |x| x > 0 }\n"),
        "{rendered}"
    );
    assert!(
        rendered.contains("blk5 = items.map { |x;tmp| tmp = x }\n"),
        "{rendered}"
    );
    assert!(
        rendered.contains("blk6 = items.map { |x| {val: x} }\n"),
        "{rendered}"
    );
    assert!(
        rendered.contains("blk7 = items.sort! { |a, b| a <=> b }\n"),
        "{rendered}"
    );
    assert!(
        rendered.contains("splat_hash = foo(**{a: 1})\n"),
        "{rendered}"
    );
    assert!(rendered.contains("not_hash = !{a: 1}\n"), "{rendered}");
    assert!(
        rendered.contains("sum_hash = {a: 1} + {b: 2}\n"),
        "{rendered}"
    );
    assert!(rendered.contains("endless_range = (1..)\n"), "{rendered}");
    assert!(rendered.contains("bitwise = lhs | rhs\n"), "{rendered}");
    assert!(
        rendered.contains("compact_t = flag ? yes_v : no_v\n"),
        "{rendered}"
    );
    assert!(
        rendered.contains(
            "kw_hash = {\n  class: \"btn\",\n  for: \"email\",\n  next: 2,\n  begin: 0,\n  end: 10,\n  if: true\n}\n"
        ),
        "{rendered}"
    );
    assert!(
        rendered.contains("items.map { |x|\n  x * 2\n}\n"),
        "{rendered}"
    );
    assert!(
        rendered.contains("items.each { |x|\n  a = x + 1\n  puts(a)\n}\n"),
        "{rendered}"
    );
    assert!(
        rendered.contains("inc_multi = -> (x) {\n  x + 1\n}\n"),
        "{rendered}"
    );
    assert!(
        rendered.contains("ans_multi = -> {\n  42\n}\n"),
        "{rendered}"
    );
    assert!(
        rendered.contains("def name=(value)\n  @name = value\nend\n"),
        "{rendered}"
    );
    assert!(
        rendered.contains("def []=(k, v)\n  @data[k] = v\nend\n"),
        "{rendered}"
    );
    assert!(
        rendered.contains("def [](k)\n  @data[k]\nend\n"),
        "{rendered}"
    );
    assert!(
        rendered.contains("def bare_kw_hash\n  {class: \"btn\", for: \"email\"}\nend\n"),
        "{rendered}"
    );
    assert!(
        rendered.contains("assigned_unless = unless ready\n  1\nelse\n  2\nend\n"),
        "{rendered}"
    );
    assert!(
        rendered.contains(
            "if {a: 1}.key?(k)\n  1\nelsif items.any? { |x| x > 0 }\n  2\nelsif cfg == {host: \"localhost\"}\n  3\nelsif {b: 2}.key?(k)\n  4\nelse\n  5\nend\n"
        ),
        "{rendered}"
    );
    assert!(
        rendered.contains("diff = items.map { |x| x } - other\n"),
        "{rendered}"
    );
    assert!(rendered.contains("lam1 = -> (x) { x + 1 }\n"), "{rendered}");
    assert!(rendered.contains("lam2 = -> { 42 }\n"), "{rendered}");
    assert!(
        rendered.contains("sym_proc = users.map(&:to_s)\n"),
        "{rendered}"
    );
    assert!(
        rendered.contains("sym_proc_interp = users.map(&:user_name)\n"),
        "{rendered}"
    );
    assert!(
        rendered.contains("semi_hash = {host: \"localhost\"}\n"),
        "{rendered}"
    );
    assert!(rendered.contains("if ready\n  start\nend\n"), "{rendered}");
    assert!(
        rendered.contains("assigned_if = if ready\n  1\nelse\n  2\nend\n"),
        "{rendered}"
    );
    assert!(
        rendered.contains("assigned_begin ||= begin\n  work\nrescue\n  nil\nend\n"),
        "{rendered}"
    );
    assert!(
        rendered.contains("assigned_case = case x\nwhen 0\n  \"zero\"\nelse\n  \"other\"\nend\n"),
        "{rendered}"
    );
    assert!(
        rendered.contains("if items.map { 1 }.any?\n  start\nend\n"),
        "{rendered}"
    );
    assert!(
        rendered.contains(
            "res = invoke(first_arg, second_arg) # trailing comment exceeding forty columns total\n"
        ),
        "{rendered}"
    );
    assert!(
        rendered.contains("cfg = {\n  host: \"localhost\", # primary\n  port: 8080\n}\n"),
        "{rendered}"
    );
    assert!(
        rendered.contains("cfg2 = {\n  host: \"localhost\", # primary\n  port: 8080\n}\n"),
        "{rendered}"
    );
    assert!(
        rendered.contains("arr = [\n  first_item, # first\n  second_item\n]\n"),
        "{rendered}"
    );
    assert!(
        rendered.contains("call_a = invoke(\n  first_arg, # first\n  second_arg\n)\n"),
        "{rendered}"
    );
    assert!(
        rendered.contains("call_b = invoke(\n  first_arg, # first\n  second_arg\n)\n"),
        "{rendered}"
    );
    assert!(
        rendered.contains(
            "if items.any? { |x| x > 0 } # non-empty\n  start\nelsif fallback # retry\n  retry_now\nelse # otherwise\n  stop\nend\n"
        ),
        "{rendered}"
    );
    assert!(
        rendered.contains(
            "case x\nwhen ..10\n  \"small\"\nin {host: h}\n  h\nelse\n  \"other\"\nend\n"
        ),
        "{rendered}"
    );
    assert!(
        rendered.contains(
            "begin\n  work\nrescue StandardError => e\n  handle(e)\nelse\n  ok\nensure\n  cleanup\nend\n"
        ),
        "{rendered}"
    );
    assert!(
        rendered.contains("def run\n  work\nrescue => e\n  handle(e)\nensure\n  cleanup\nend\n"),
        "{rendered}"
    );
    assert!(
        rendered.contains("class Box\n  work\nrescue => e\n  handle(e)\nend\n"),
        "{rendered}"
    );
    assert!(
        rendered.contains("module Helpers\n  work\nensure\n  cleanup\nend\n"),
        "{rendered}"
    );
    assert!(
        rendered.contains(
            "items.each do |item|\n  process(item)\nrescue StandardError => e\n  handle(e)\nensure\n  cleanup\nend\n"
        ),
        "{rendered}"
    );
}
