use sigil_stitch::lang::bash::Bash;
use sigil_stitch::prelude::*;

#[test]
fn functions_imports_and_suffixes_render_cleanly_across_indents() {
    let import_only = FileSpec::builder_with("imports.bash", Bash::new())
        .add_import(ImportSpec::side_effect("./lib/utils.sh"))
        .add_import(ImportSpec::side_effect("./lib/config.sh"))
        .build()
        .unwrap();
    assert_eq!(
        import_only.render(80).unwrap(),
        "source \"./lib/config.sh\"\nsource \"./lib/utils.sh\"\n"
    );

    let func = FunSpec::builder("deploy")
        .doc("Deploy the app.")
        .doc("")
        .doc("Uses configured defaults.")
        .suffix("# entry point")
        .body(
            sigil_quote!(Bash {
                echo $S("deploying")
            })
            .unwrap(),
        )
        .build()
        .unwrap();

    for (lang, indent) in [
        (Bash::new(), "    "),
        (Bash::new().with_indent("  "), "  "),
        (Bash::new().with_indent("\t"), "\t"),
    ] {
        let rendered = FileSpec::builder_with("deploy.bash", lang)
            .add_function(func.clone())
            .build()
            .unwrap()
            .render(40)
            .unwrap();
        assert_eq!(
            rendered,
            format!(
                "# Deploy the app.\n\
                 #\n\
                 # Uses configured defaults.\n\
                 function deploy() {{ # entry point\n\
                 {indent}echo \"deploying\"\n\
                 }}\n"
            )
        );
    }

    let raw_suffix = FunSpec::builder("raw_fn")
        .suffix("/* raw */")
        .body(CodeBlock::of("echo ok", ()).unwrap())
        .build()
        .unwrap();
    assert_eq!(
        FileSpec::builder_with("raw.bash", Bash::new())
            .add_function(raw_suffix)
            .build()
            .unwrap()
            .render(80)
            .unwrap(),
        "function raw_fn() { /* raw */\n    echo ok\n}\n"
    );
}

#[test]
fn quoted_bash_arrays_wrap_without_commas_and_support_for_loops() {
    let items = [
        "very_long_first_service",
        "very_long_second_service",
        "very_long_third_service",
    ];
    let empty: [&str; 0] = [];
    let single = ["only_service"];
    let groups: [&[&str]; 2] = [&["x", "y"], &["z"]];

    let block = sigil_quote!(Bash {
        EMPTY=()
        ONE_LIT=($L("only"))
        SHORT=(one two three)
        declare -a LONG=(very_long_first_service very_long_second_service very_long_third_service)
        local -a APP=($S("alpha") $S("beta") $S("gamma"))
        ARR+=(x y)
        ARR+=(very_long_appended_first very_long_appended_second)
        declare -A MAP=([host]=$S("localhost") [port]=$S("8080"))
        FOR_EMPTY=($for(item in &empty; separator = " ", trailing = true) { $S(*item) })
        FOR_ONE=($for(item in &single; separator = " ", trailing = true) { $S(*item) })
        FOR_NO_TRAIL=($for(item in &single; separator = " ") { $S(*item) })
        FOR_COMMA=($for(item in &single; separator = ",") { $S(*item) })
        FOR_MANY=($for(item in &items; separator = " ", trailing = true) { $S(*item) })
        FOR_MULTILINE=(
            $for(item in &single; separator = " ") { $S(*item) }
        )
        FOR_MIXED=($S("head") $for(item in &single; separator = " ") { $N(*item) })
        FOR_MIXED_EMPTY=($V("100%") $for(item in &empty; separator = " ") { $S(*item) })
        FOR_MIXED_PCT=("100%" $for(item in &empty; separator = " ") { $S(*item) })
        FOR_MIXED_BETWEEN=($S("head") $for(item in &empty; separator = " ") { $S(*item) } $S("tail"))
        FOR_MIXED_PRE=(pre-$for(item in &single; separator = " ") { $N(*item) })
        FOR_COMMENT=($for(item in &single; separator = " ") { $S(*item) } $comment("note"))
        FOR_MIXED_COMMENT=($S("a") $for(item in &single; separator = " ") { $S(*item) } $comment("note"))
        FOR_EMPTY_COMMENT=($S("a") $for(item in &empty; separator = " ") { $S(*item) } $comment("note"))
        FOR_NESTED=($for(g in &groups; separator = " ") { $for(item in *g; separator = " ") { $S(*item) } })
        $N("DYN_ARR")+=($S("item"))
        FORCED=(
            $comment("section")
            NAME=myapp
            VERSION=1.0.0
        )
        COMMENTED=($S("first") $comment("one") $S("second_longer") $comment("two"))
        LEADING_COMMENT=($comment("first") $S("alpha") $S("beta"))
    })
    .unwrap();

    let file = FileSpec::builder_with("arrays.bash", Bash::new())
        .add_code(block)
        .build()
        .unwrap();
    let wide = file.render(100).unwrap();
    let narrow = file.render(40).unwrap();

    assert!(wide.contains("EMPTY=()\n"), "{wide}");
    assert!(wide.contains("ONE_LIT=(only)\n"), "{wide}");
    assert!(wide.contains("SHORT=(one two three)\n"), "{wide}");
    assert!(
        wide.contains(
            "declare -a LONG=(very_long_first_service very_long_second_service very_long_third_service)\n"
        ),
        "{wide}"
    );
    assert!(
        wide.contains("declare -A MAP=([host]=\"localhost\" [port]=\"8080\")\n"),
        "associative array keys must stay tight:\n{wide}"
    );
    assert!(wide.contains("ARR+=(x y)\n"), "{wide}");
    assert!(wide.contains("FOR_EMPTY=()\n"), "{wide}");
    assert!(wide.contains("FOR_ONE=(\"only_service\")\n"), "{wide}");
    assert!(wide.contains("FOR_NO_TRAIL=(\"only_service\")\n"), "{wide}");
    assert!(wide.contains("FOR_COMMA=(\"only_service\")\n"), "{wide}");
    assert!(
        wide.contains("FOR_MULTILINE=(\n    \"only_service\"\n)\n"),
        "{wide}"
    );
    assert!(
        wide.contains("FOR_MIXED=(\"head\" only_service)\n"),
        "{wide}"
    );
    assert!(
        wide.contains("FOR_MIXED_EMPTY=(100%)\n"),
        "empty mixed $for must not leave a trailing space:\n{wide}"
    );
    assert!(wide.contains("FOR_MIXED_PCT=(\"100%\")\n"), "{wide}");
    assert!(
        wide.contains("FOR_MIXED_BETWEEN=(\"head\" \"tail\")\n"),
        "{wide}"
    );
    assert!(
        wide.contains("FOR_MIXED_PRE=(pre-only_service)\n"),
        "attached prefix before $for must not insert a space:\n{wide}"
    );
    assert!(
        wide.contains("FOR_COMMENT=(\n    \"only_service\" # note\n)\n"),
        "comment after $for must attach to last item without spurious break:\n{wide}"
    );
    assert!(
        wide.contains("FOR_MIXED_COMMENT=(\n    \"a\"\n    \"only_service\" # note\n)\n"),
        "{wide}"
    );
    assert!(
        wide.contains("FOR_EMPTY_COMMENT=(\n    \"a\" # note\n)\n"),
        "{wide}"
    );
    assert!(wide.contains("FOR_NESTED=(\"x\" \"y\" \"z\")\n"), "{wide}");
    assert!(wide.contains("DYN_ARR+=(\"item\")\n"), "{wide}");
    assert!(
        wide.contains("LEADING_COMMENT=(\n    # first\n    \"alpha\"\n    \"beta\"\n)\n"),
        "{wide}"
    );

    assert!(
        narrow.contains(
            "declare -a LONG=(\n    very_long_first_service\n    very_long_second_service\n    very_long_third_service\n)\n"
        ),
        "{narrow}"
    );
    assert!(
        narrow.contains("ARR+=(\n    very_long_appended_first\n    very_long_appended_second\n)\n"),
        "{narrow}"
    );
    assert!(
        narrow.contains("declare -A MAP=(\n    [host]=\"localhost\"\n    [port]=\"8080\"\n)\n"),
        "{narrow}"
    );
    assert!(
        narrow.contains(
            "FOR_MANY=(\n    \"very_long_first_service\"\n    \"very_long_second_service\"\n    \"very_long_third_service\"\n)\n"
        ),
        "loop array must omit commas:\n{narrow}"
    );
    assert!(
        narrow.contains("FORCED=(\n    # section\n    NAME=myapp\n    VERSION=1.0.0\n)\n"),
        "{narrow}"
    );
    assert!(
        narrow
            .contains("COMMENTED=(\n    \"first\"         # one\n    \"second_longer\" # two\n)\n"),
        "inline comments in arrays must break and align:\n{narrow}"
    );
}

#[test]
fn quoted_bash_chains_paths_redirections_expansions_and_control_flow() {
    let raw_cmd = CodeBlock::of("raw_left", ()).unwrap();
    let block = sigil_quote!(Bash {
        ls /usr/local/bin
        cat /etc/hosts
        cp /src/a /dst/b
        echo $S("hi") >/dev/null
        echo $S("hi") >/dev/null 2>&1
        echo $S("hi") 2>&1
        echo $S("hi") 2>/dev/null
        echo $S("hi") 2>err.txt
        echo $S("hi") 1>&2
        echo $S("hi") >&2
        echo $S("hi") &>/dev/null
        echo $S("hi") >>file.log
        echo $S("hi") 2>>err.log
        echo $S("hi") 2>|file.txt
        echo $S("hi") >|file.txt
        echo 123 >out.txt
        read -r line <<<$S("hi")
        exec 3>&- 4>&-
        cmd 2>&- arg
        exec 3<&- 4<&-
        exec 3>&- && echo ok
        diff <(cat a) <(cat b)
        echo {a,b}
        echo $${!arr[@]}
        echo $${var/old/new}
        echo $$((a/b))
        echo $$( (x=1) )
        (cmd)
        VAR+=foo
        arr[0]+=bar
        local name=$${1:?Usage}
        echo $${foo:-bar} $${foo:+alt} $${foo:=bar} $${foo:?msg} $${arr:0:3} $${#arr[@]}
        :
        : $V("\"${VAR:=default}\"")

        cat /etc/hosts | grep -v $S("^#") | sort -u | wc -l
        cat /etc/hosts $comment("pre-pipe") | grep -v $S("^#") | $comment("post-pipe") sort -u
        run_primary |& tee /tmp/run.log && echo $S("done") || echo $S("failed")
        $C(raw_cmd) | $L("very_long_opaque_right_hand_command_name")

        ping_host() {
            echo ok
        }

        my-func() {
            echo $S("hyphenated")
        }

        function keyword_fn {
            echo $S("keyword")
        }

        { cmd1; cmd2; }

        if [[ -f $V("\"$a\"") && -r $V("\"$a\"") ]]; $comment("inside brackets") {
            echo $S("readable")
        } elif [[ $$a =~ foo ]]; {
            echo $S("regex")
        } elif test -n $${b:-}; {
            echo $S("param")
        } elif test -f file_{a,b}; {
            echo $S("brace")
        } elif ((a = 1 && a + b > 10 && c += 1)); {
            echo $$((a += 1))
        } elif test -f /tmp/alpha_file && test -f /tmp/beta_file; {
            echo $S("both")
        } else $comment("otherwise") {
            echo $S("missing")
        }

        if test -f /etc/hosts && grep -q localhost /etc/hosts; then $comment("chained") {
            echo $S("resolved")
        }

        while test -f /tmp/lock && test -r /tmp/lock; do $comment("wait") {
            sleep 1
        }

        until ready; {
            sleep 1
        }

        select item in a b; $comment("choose") {
            echo $V("\"$item\"")
            break
        }

        case $V("\"$1\"") in {
            $comment("first leading comment")
            $comment("second leading comment")
            (start | restart)
                start_service
                ;;

            (fast) echo $S("quick") ;;
            (calc)
                echo $$((1 + 2)) ;;
            (fall)
                echo $S("falling")
                ;&
            $if(true) {
                (cond)
                    echo $S("cond")
                    ;;&
            }
            $for(arm in &["alpha", "beta"]) {
                ($N(*arm))
                    echo $S(*arm) ;;
            }
            (*)
                echo $S("usage")
                ;;
            $comment("trailing comment")
        }

        case $V("\"$2\"") in {
            (only) echo $S("one") ;;
        }
    })
    .unwrap();

    let file = FileSpec::builder_with("shell.bash", Bash::new())
        .add_code(block)
        .build()
        .unwrap();
    let wide = file.render(100).unwrap();
    let narrow = file.render(36).unwrap();

    assert!(wide.contains("ls /usr/local/bin\n"), "{wide}");
    assert!(wide.contains("cat /etc/hosts\n"), "{wide}");
    assert!(wide.contains("cp /src/a /dst/b\n"), "{wide}");
    assert!(wide.contains("echo \"hi\" >/dev/null\n"), "{wide}");
    assert!(wide.contains("echo \"hi\" >/dev/null 2>&1\n"), "{wide}");
    assert!(wide.contains("echo \"hi\" 2>&1\n"), "{wide}");
    assert!(wide.contains("echo \"hi\" 2>/dev/null\n"), "{wide}");
    assert!(wide.contains("echo \"hi\" 2>err.txt\n"), "{wide}");
    assert!(wide.contains("echo \"hi\" 1>&2\n"), "{wide}");
    assert!(wide.contains("echo \"hi\" >&2\n"), "{wide}");
    assert!(wide.contains("echo \"hi\" &>/dev/null\n"), "{wide}");
    assert!(wide.contains("echo \"hi\" >>file.log\n"), "{wide}");
    assert!(wide.contains("echo \"hi\" 2>>err.log\n"), "{wide}");
    assert!(wide.contains("echo \"hi\" 2>|file.txt\n"), "{wide}");
    assert!(wide.contains("echo \"hi\" >|file.txt\n"), "{wide}");
    assert!(wide.contains("echo 123 >out.txt\n"), "{wide}");
    assert!(wide.contains("read -r line <<<\"hi\"\n"), "{wide}");
    assert!(wide.contains("exec 3>&- 4>&-\n"), "{wide}");
    assert!(wide.contains("cmd 2>&- arg\n"), "{wide}");
    assert!(wide.contains("exec 3<&- 4<&-\n"), "{wide}");
    assert!(wide.contains("exec 3>&- && echo ok\n"), "{wide}");
    assert!(wide.contains("diff <(cat a) <(cat b)\n"), "{wide}");
    assert!(wide.contains("echo {a,b}\n"), "{wide}");
    assert!(wide.contains("echo ${!arr[@]}\n"), "{wide}");
    assert!(wide.contains("echo ${var/old/new}\n"), "{wide}");
    assert!(wide.contains("echo $((a / b))\n"), "{wide}");
    assert!(wide.contains("echo $( (x=1) )\n"), "{wide}");
    assert!(wide.contains("(cmd)\n"), "{wide}");
    assert!(wide.contains("VAR+=foo\n"), "{wide}");
    assert!(wide.contains("arr[0]+=bar\n"), "{wide}");
    assert!(wide.contains("local name=${1:?Usage}\n"), "{wide}");
    assert!(
        wide.contains(
            "echo ${foo:-bar} ${foo:+alt} ${foo:=bar} ${foo:?msg} ${arr:0:3} ${#arr[@]}\n"
        ),
        "{wide}"
    );
    assert!(wide.contains(":\n: \"${VAR:=default}\"\n"), "{wide}");
    assert!(
        wide.contains("ping_host() {\n    echo ok\n}\n"),
        "POSIX function without `function` keyword or `$` markers must be ControlFlow:\n{wide}"
    );
    assert!(
        wide.contains("my-func() {\n    echo \"hyphenated\"\n}\n"),
        "{wide}"
    );
    assert!(
        wide.contains("function keyword_fn {\n    echo \"keyword\"\n}\n"),
        "{wide}"
    );
    assert!(
        wide.contains("{\n    cmd1\n    cmd2\n}\n"),
        "standalone command group must emit `{{` with no leading space:\n{wide}"
    );
    assert!(
        wide.contains("if [[ -f \"$a\" && -r \"$a\" ]]; then # inside brackets\n"),
        "{wide}"
    );
    assert!(wide.contains("elif [[ $a =~ foo ]]; then\n"), "{wide}");
    assert!(wide.contains("elif test -n ${b:-}; then\n"), "{wide}");
    assert!(wide.contains("elif test -f file_{a,b}; then\n"), "{wide}");
    assert!(
        wide.contains("elif ((a = 1 && a + b > 10 && c += 1)); then\n    echo $((a += 1))\n"),
        "{wide}"
    );
    assert!(
        wide.contains("elif test -f /tmp/alpha_file && test -f /tmp/beta_file; then\n"),
        "{wide}"
    );
    assert!(
        narrow.contains("elif test -f /tmp/alpha_file &&\n    test -f /tmp/beta_file; then\n"),
        "elif command chain must wrap at narrow width:\n{narrow}"
    );
    assert!(wide.contains("else # otherwise\n"), "{wide}");
    assert!(
        wide.contains("while test -f /tmp/lock && test -r /tmp/lock; do # wait\n"),
        "{wide}"
    );
    assert!(wide.contains("until ready; do\n"), "{wide}");
    assert!(wide.contains("select item in a b; do # choose\n"), "{wide}");
    assert!(
        wide.contains(
            "case \"$1\" in\n# first leading comment\n# second leading comment\n(start | restart)\n    start_service\n    ;;\n\n(fast) echo \"quick\" ;;\n(calc)\n    echo $((1 + 2)) ;;\n(fall)\n    echo \"falling\"\n    ;&\n(cond)\n    echo \"cond\"\n    ;;&\n(alpha)\n    echo \"alpha\" ;;\n(beta)\n    echo \"beta\" ;;\n(*)\n    echo \"usage\"\n    ;;\n    # trailing comment\nesac\n\ncase \"$2\" in\n(only) echo \"one\" ;;\nesac\n"
        ),
        "{wide}"
    );

    // Width-aware pipelines & logical chains wrap at narrow width, while
    // `$C`/`$L` chains and `[[ ... && ... ]]` stay conservatively unwrapped.
    assert!(
        narrow.contains("cat /etc/hosts |\n    grep -v \"^#\" |\n    sort -u |\n    wc -l\n"),
        "{narrow}"
    );
    assert!(
        narrow.contains(
            "run_primary |&\n    tee /tmp/run.log &&\n    echo \"done\" ||\n    echo \"failed\"\n"
        ),
        "{narrow}"
    );
    assert!(
        narrow.contains(
            "if test -f /etc/hosts &&\n    grep -q localhost /etc/hosts; then # chained\n"
        ),
        "{narrow}"
    );
    assert!(
        narrow.contains("raw_left | very_long_opaque_right_hand_command_name\n"),
        "bare $C/$L chain must stay unwrapped:\n{narrow}"
    );
    assert!(
        narrow.contains("if [[ -f \"$a\" && -r \"$a\" ]]; then # inside brackets\n"),
        "&& inside [[ ... ]] must not wrap:\n{narrow}"
    );
}
