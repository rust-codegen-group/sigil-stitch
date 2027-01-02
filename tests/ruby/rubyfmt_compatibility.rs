use std::io::Write;
use std::process::{Command, Stdio};
use std::sync::Once;

use sigil_stitch::lang::ruby::Ruby;
use sigil_stitch::prelude::*;
use sigil_stitch::spec::modifiers::{TypeKind, Visibility};

/// `rubyfmt 0.14.1` is a zero-configuration 2-space, 120-column formatter.
const RUBYFMT_WIDTH: usize = 120;

fn rubyfmt_bin() -> String {
    std::env::var("SIGIL_RUBYFMT_BIN").unwrap_or_else(|_| "rubyfmt".to_owned())
}

fn run_rubyfmt(source: &str) -> std::process::Output {
    static CHECK_VERSION: Once = Once::new();
    let bin = rubyfmt_bin();
    CHECK_VERSION.call_once(|| {
        let output = Command::new(&bin)
            .arg("--version")
            .output()
            .expect("the pinned rubyfmt 0.14.1 oracle must be installed");
        assert!(
            output.status.success(),
            "rubyfmt --version failed: {output:?}"
        );
        let version = String::from_utf8_lossy(&output.stdout);
        assert_eq!(
            version.trim(),
            "rubyfmt 0.14.1",
            "unexpected rubyfmt oracle version; run scripts/check-rubyfmt-ruby.sh"
        );
    });

    let mut child = Command::new(&bin)
        .arg("--fail-fast")
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()
        .expect("the pinned rubyfmt oracle must be runnable");

    child
        .stdin
        .take()
        .expect("stdin piped")
        .write_all(source.as_bytes())
        .expect("write Ruby source to rubyfmt stdin");

    child.wait_with_output().expect("wait on rubyfmt")
}

fn assert_rubyfmt_fixed_point(source: &str, label: &str) {
    let output = run_rubyfmt(source);
    let stderr = String::from_utf8_lossy(&output.stderr);
    let stdout = String::from_utf8_lossy(&output.stdout);
    assert!(
        output.status.success() && stderr.is_empty(),
        "rubyfmt failed on {label} (status={:?}):\nstderr:\n{stderr}\ninput:\n{source}",
        output.status
    );
    assert_eq!(
        stdout, source,
        "rubyfmt changed {label}:\n--- expected (generated) ---\n{source}\n--- rubyfmt output ---\n{stdout}"
    );
}

fn assert_rubyfmt_file(file: &FileSpec, label: &str) {
    let rendered = file.render(RUBYFMT_WIDTH).unwrap();
    assert_rubyfmt_fixed_point(&rendered, label);
}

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
#[ignore = "requires rubyfmt 0.14.1; run scripts/check-rubyfmt-ruby.sh"]
fn declarations_classes_modules_enums_methods_and_imports_are_rubyfmt_fixed_points() {
    let import_only = FileSpec::builder_with("imports.rb", Ruby::new())
        .add_import(ImportSpec::side_effect("json"))
        .add_import(ImportSpec::side_effect("net/http"))
        .add_import(ImportSpec::named("set", "Set"))
        .build()
        .unwrap();
    assert_rubyfmt_file(&import_only, "import_only");

    let empty_class = TypeSpec::builder("Empty", TypeKind::Class)
        .doc("An intentionally empty class.")
        .build()
        .unwrap();

    let empty_module = TypeSpec::builder("EmptyModule", TypeKind::Trait)
        .doc("An intentionally empty module.")
        .build()
        .unwrap();

    let status_enum = TypeSpec::builder("Status", TypeKind::Enum)
        .doc("Request lifecycle status codes.")
        .doc("")
        .doc("Mirrors HTTP status families.")
        .add_variant(
            EnumVariantSpec::builder("OK")
                .doc("Request succeeded.")
                .build()
                .unwrap(),
        )
        .add_variant(
            EnumVariantSpec::builder("CREATED")
                .discriminant(CodeBlock::of("201", ()).unwrap())
                .build()
                .unwrap(),
        )
        .add_variant(
            EnumVariantSpec::builder("DEFAULT_CONFIG")
                .discriminant(
                    sigil_quote!(Ruby {
                        {very_long_host_configuration_key: $S("https://api.example.com/v1/endpoint"), very_long_timeout_configuration_key: 5000, very_long_retry_limit_key: 3}
                    })
                    .unwrap(),
                )
                .build()
                .unwrap(),
        )
        .add_variant(
            EnumVariantSpec::builder("RETRY_DELAYS")
                .discriminant(
                    sigil_quote!(Ruby {
                        [very_long_initial_retry_delay_milliseconds, very_long_second_retry_delay_milliseconds, very_long_third_retry_delay_milliseconds]
                    })
                    .unwrap(),
                )
                .build()
                .unwrap(),
        )
        .extra_member(CodeBlock::of("attr_reader :code\n", ()).unwrap())
        .build()
        .unwrap();

    let base_http = TypeName::importable("net/http", "Net::HTTP");
    let service_class = TypeSpec::builder("ApiClient", TypeKind::Class)
        .doc("HTTP client with inherited, public, private, and protected methods.")
        .extends(base_http)
        .add_method(
            FunSpec::builder("initialize")
                .doc("Builds a client with a default timeout.")
                .add_param(param("host"))
                .add_param(default_param("timeout", "30"))
                .body(
                    sigil_quote!(Ruby {
                        @host = host
                        @timeout = timeout
                    })
                    .unwrap(),
                )
                .build()
                .unwrap(),
        )
        .add_method(
            FunSpec::builder("ping")
                .doc("Zero-parameter method omits empty parentheses.")
                .body(stmt_body("true"))
                .build()
                .unwrap(),
        )
        .add_method(
            FunSpec::builder("dispatch_request")
                .visibility(Visibility::Public)
                .doc("Long signature exceeds 120 columns and wraps without trailing commas.")
                .add_param(param("very_long_first_parameter_name"))
                .add_param(param("very_long_second_parameter_name"))
                .add_param(default_param(
                    "very_long_third_parameter_name",
                    "\"https://default.example.com/api\"",
                ))
                .add_param(param("class"))
                .body(stmt_body("very_long_first_parameter_name"))
                .build()
                .unwrap(),
        )
        .add_method(
            FunSpec::builder("build_headers")
                .visibility(Visibility::Private)
                .doc("Private helper attaches its doc comment directly to def.")
                .body(
                    sigil_quote!(Ruby {
                        {accept: $S("application/json"), host: @host}
                    })
                    .unwrap(),
                )
                .build()
                .unwrap(),
        )
        .add_method(
            FunSpec::builder("shared_timeout")
                .visibility(Visibility::Protected)
                .body(stmt_body("@timeout"))
                .build()
                .unwrap(),
        )
        .add_method(
            FunSpec::builder("noop")
                .body(CodeBlock::builder().build().unwrap())
                .build()
                .unwrap(),
        )
        .extra_member(CodeBlock::of("attr_reader :host\n", ()).unwrap())
        .build()
        .unwrap();

    let helper_module = TypeSpec::builder("Formatting", TypeKind::Trait)
        .doc("Shared formatting helpers.")
        .add_method(
            FunSpec::builder("label")
                .add_param(param("name"))
                .body(
                    sigil_quote!(Ruby {
                        "Item: #{name}"
                    })
                    .unwrap(),
                )
                .build()
                .unwrap(),
        )
        .add_method(
            FunSpec::builder("normalize")
                .visibility(Visibility::Private)
                .body(stmt_body("nil"))
                .build()
                .unwrap(),
        )
        .build()
        .unwrap();

    let top_level = FunSpec::builder("run_batch")
        .doc("Top-level function with escaped reserved parameter.")
        .add_param(param("items"))
        .add_param(default_param("end", "0"))
        .body(stmt_body("items.length + end_"))
        .build()
        .unwrap();

    let file = FileSpec::builder_with("declarations.rb", Ruby::new())
        .add_type(empty_class)
        .add_type(empty_module)
        .add_type(status_enum)
        .add_type(service_class)
        .add_type(helper_module)
        .add_function(top_level)
        .build()
        .unwrap();
    assert_rubyfmt_file(&file, "declarations");
}

#[test]
#[ignore = "requires rubyfmt 0.14.1; run scripts/check-rubyfmt-ruby.sh"]
fn quoted_ruby_collections_calls_blocks_lambdas_and_loops_are_rubyfmt_fixed_points() {
    let block = sigil_quote!(Ruby {
        $comment("Short and overflowing calls, arrays, hashes, and nested structures")
        empty_arr = []
        empty_hash = {}
        short_arr = [1, 2, 3]
        short_hash = {host: $S("localhost"), port: 8080}
        rocket_hash = {$S("a") => 1, $S("b") => 2}
        sym_hash = {:a => 1, :b => 2}
        explicit_multiline_hash = {
            host: $S("localhost"),
            port: 8080,
            debug: true
        }
        explicit_multiline_array = [
            $S("alpha"),
            $S("beta"),
            $S("gamma")
        ]
        long_array = [very_long_first_element_name, very_long_second_element_name, very_long_third_element_name, very_long_fourth_element_name]
        long_hash = {very_long_host_key_name: $S("https://api.example.com/v1/endpoint"), very_long_port_key_name: 8080, very_long_debug_key_name: true}
        nested_hash = {first_very_long_key_name: 1, second_very_long_key_name: {inner_alpha_key_name: 2, inner_beta_key_name: 3, inner_gamma_key_name: 4}}
        short_call = connect(host: $S("localhost"), port: 8080)
        long_call = process_request(very_long_first_argument_name, very_long_second_argument_name, very_long_third_argument_name, fourth_arg)
        long_kw_call = connect(very_long_host_parameter_name: $S("localhost.example.com"), very_long_port_parameter_name: 8080, very_long_timeout_parameter_name: 5000)
        wrapped_single_hash = very_long_create_client_function_name({very_long_host_key: $S("https://very-long-api.example.com/v1/endpoint"), very_long_timeout_key: 5000})
        double_wrapped_hash = very_long_create_client_function_name({very_long_host_key: $S("https://very-long-api.example.com/v1/endpoint"), very_long_timeout_key: 5000, very_long_retry_count: 3})
        long_subscript = matrix[very_long_first_index_expression_name, very_long_second_index_expression_name, very_long_third_index_expression_name]
        fallback_hash = x || {host: $S("localhost")}
        guarded_hash = x && {host: $S("localhost")}
        picked_hash = cond ? {a: 1} : {b: 2}
        memoized ||= {port: 8080}
        or_hash = (a or {x: 1})
        and_hash = (a and {x: 1})
        neg_hash = not({x: 1})
        kw_splat = foo(**{a: 1})
        bang_hash = !{a: 1}
        sum_hash = {a: 1} + {b: 2}
        mapped_hash = items.map { |x| {val: x} }
        sorted = items.sort! { |a, b| a <=> b }
        keyword_hash = {
            class: $S("btn"),
            for: $S("email"),
            next: 2,
            begin: 0,
            end: 10,
            if: true
        }
        doubled = items.map { |x| x * 2 }
        block_local_inline = items.map { |x; tmp| tmp = x }
        constant_blk = items.map { 42 }
        empty_blk = items.map {}
        pairs_sum = pairs.map { |k, v| k + v }
        chained = items.map { |x| x * 2 }.select { |x| x > 4 }
        by_symbol = users.map(&:name)
        inc = ->(x) { x + 1 }
        answer = -> { 42 }
        add = -> (x, y = 1) { x + y }
        long_lambda = -> (very_long_first_parameter_name_here, very_long_second_parameter_name_here, very_long_third_parameter_name_here, fourth) { fourth }

        multiline_map = items.map { |x|
            y = x + 1
            y * 2
        }

        items.each { |x| a = x + 1; puts(a) }

        items.each { a = 1; puts(a) }

        items.map {
            42
        }

        multiline_inc = -> (x) {
            y = x + 1
            y * 2
        }

        multiline_answer = -> {
            42
        }

        fn = -> (x, y) do {
            x + y
        }

        items.each do |item| {
            puts(item)
        }

        items.each do |x; tmp| {
            tmp = x
            puts(tmp)
        }

        pairs.each do |k, v| {
            puts(k, v)
        }

        loop do {
            break
        }

        def configure(very_long_host_parameter_name = $S("https://very-long-default-host.example.com/api/v1"), very_long_port_parameter_name = 8080) {
            very_long_host_parameter_name
        }

        def forward(a, *rest, b: 1, verbose:, **kw, &blk) {
            g(a, *rest, b: b, **kw, &blk)
        }

        def name=(value) {
            @name = value
        }

        def self.name=(value) {
            @name = value
        }

        def []=(k, v) {
            @data[k] = v
        }

        def [](k) {
            @data[k]
        }

        def self.[]=(very_long_first_index_key_parameter_name, very_long_second_index_key_parameter_name, very_long_assigned_value_parameter) {
            @store[very_long_first_index_key_parameter_name] = very_long_assigned_value_parameter
        }

        def defaults {
            {host: $S("localhost"), port: 8080}
        }

        def html_attrs {
            {class: $S("btn"), for: $S("email")}
        }

        def multiline_html_attrs {
            {
                class: $S("btn"),
                for: $S("email"),
                next: 2,
                begin: 0,
                end: 10,
                if: true
            }
        }
    })
    .unwrap();

    let file = FileSpec::builder_with("quoted_groups.rb", Ruby::new())
        .add_code(block)
        .build()
        .unwrap();
    assert_rubyfmt_file(&file, "quoted_groups");

    // `$for` and `$if` loops across 0 / 1 / N items verify zero trailing commas
    // even when `trailing = true` is passed.
    let empty: &[&str] = &[];
    let one: &[&str] = &["very_long_single_argument_name_for_rubyfmt_verification"];
    let many: &[&str] = &[
        "very_long_first_argument_name_for_rubyfmt",
        "very_long_second_argument_name_for_rubyfmt",
        "very_long_third_argument_name_for_rubyfmt",
    ];
    let include_extra = true;
    let loop_block = sigil_quote!(Ruby {
        empty_list = [$for(item in empty; separator = ", ", trailing = true) { $N(*item) }]
        empty_map = {$for(item in empty; separator = ", ", trailing = true) { $N(*item): 1 }}
        one_list = [$for(item in one; separator = ", ", trailing = true) { $N(*item) }]
        one_map = {$for(item in one; separator = ", ", trailing = true) { $N(*item): 1 }}
        one_call = invoke($for(item in one; separator = ", ", trailing = true) { $N(*item) })
        many_list = [$for(item in many; separator = ", ", trailing = true) { $N(*item) }]
        many_map = {$for(item in many; separator = ", ", trailing = true) { $N(*item): 1 }}
        many_call = invoke($for(item in many; separator = ", ", trailing = true) { $N(*item) })
        $if(include_extra) {
            def accept($for(item in many; separator = ", ", trailing = true) { $N(*item) }) {
                very_long_first_argument_name_for_rubyfmt
            }
        }
    })
    .unwrap();
    let loop_file = FileSpec::builder_with("quoted_loops.rb", Ruby::new())
        .add_code(loop_block)
        .build()
        .unwrap();
    assert_rubyfmt_file(&loop_file, "quoted_loops");
}

#[test]
#[ignore = "requires rubyfmt 0.14.1; run scripts/check-rubyfmt-ruby.sh"]
fn quoted_ruby_operators_and_control_flow_are_rubyfmt_fixed_points() {
    let sym = "ok";
    let key_val = "user_name";
    let extra_cases = ["alpha", "beta"];
    let include_fallback = true;
    let block = sigil_quote!(Ruby {
        $comment("Operators, predicates, safe navigation, constants, and ranges")
        a = x.empty?
        b = items.include?(x)
        c = x.empty? && status == :$N(sym)
        d = defined?(x)
        e = s =~ pat
        f = s !~ pat
        g = ~x
        h = user&.name
        i = foo(x)&.bar
        j = ::Foo
        k = ::Net::HTTP
        l = 0..5
        m = 0...5
        n = 1..-1
        o = ..10
        p = ...10
        endless = (1..)
        bitwise_or = lhs | rhs
        compact_ternary = flag?yes_val:no_val
        q = a and -b
        r = not -x
        s = a or -b
        t = a ** b
        u = a <=> b
        v = a === b
        w = x.empty? ? :yes : :no
        z = items.include?(x) ? :yes : :no
        kv = {key:$N(key_val), flag:true}
        items.sort!
        obj.merge!(other)
        $$stdout.puts($S("ready"))

        if {a: 1}.key?(k) {
            puts($S("hash_key"))
        } elsif items.any? { |item| item > 0 } {
            puts($S("positive"))
        } elsif cfg == {host: $S("localhost")} {
            puts($S("local"))
        } elsif {b: 2}.key?(k) {
            puts($S("second_hash"))
        } else {
            puts($S("zero"))
        }

        unless ready {
            wait
        } else {
            start
        }

        while x > 0 {
            x -= 1
        }

        until done {
            step
        }

        for i in 0..5 {
            puts(i)
        }

        assigned_if = if ready {
            1
        } else {
            2
        }

        assigned_unless = unless ready {
            1
        } else {
            2
        }

        assigned_case = case x {
            when 0
                $S("zero")
            else
                $S("other")
        }

        assigned_begin = begin {
            work
        } rescue => e {
            nil
        }

        def ret_case(x) {
            return case x {
                when 0
                    $S("zero")
                else
                    $S("other")
            }
        }

        def ret_begin {
            return begin {
                work
            } rescue => e {
                nil
            }
        }

        case x {
            $comment("zero branch")
            when 0
                $S("zero")
            when 1
            when 2
                $S("one_or_two")
            when ..10
                $S("small")
            when 11..20, 21..30
                $S("medium")
            else
                $S("many")
        }

        case {
            when x > 0
                1
            when x < 0
                -1
            else
                0
        }

        case tag {
            $for(item in &extra_cases) {
                when $S(*item)
                    $S(*item)
            }
            $if(include_fallback) {
                else
                    $S("fallback")
            }
        }

        case payload {
            in Integer => n
                n
            in [first, second]
                first + second
            in {host: host_name}
                host_name
            else
                0
        }

        begin {
            work
        } rescue ArgumentError, TypeError => e {
            log(e)
        } rescue => e {
            fallback(e)
        } else {
            ok
        } ensure {
            cleanup
        }

        def fetch {
            get_data
        } rescue IOError => e {
            log(e)
        } else {
            ok
        } ensure {
            close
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

    let file = FileSpec::builder_with("quoted_cf_ops.rb", Ruby::new())
        .add_code(block)
        .build()
        .unwrap();
    assert_rubyfmt_file(&file, "quoted_cf_ops");
}

#[test]
#[ignore = "requires rubyfmt 0.14.1; run scripts/check-rubyfmt-ruby.sh"]
fn rubyfmt_oracle_fails_closed_on_malformed_and_unformatted_ruby() {
    let syntax_error = run_rubyfmt("def broken(\n  a,\n)\n  a\nend\n");
    assert!(
        !syntax_error.status.success(),
        "rubyfmt must reject invalid Ruby trailing parameter comma"
    );

    let unformatted = "def work()\n  x = { a: 1 }\nend\n";
    let formatted = run_rubyfmt(unformatted);
    assert!(formatted.status.success());
    assert_ne!(
        String::from_utf8_lossy(&formatted.stdout),
        unformatted,
        "rubyfmt must normalize unformatted Ruby so fixed-point checks catch drift"
    );
}
