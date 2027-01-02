use sigil_stitch::lang::zsh::Zsh;
use sigil_stitch::prelude::*;

#[test]
fn zsh_functions_imports_and_percent_escaping_across_indents() {
    let import_only = FileSpec::builder_with("imports.zsh", Zsh::new())
        .add_import(ImportSpec::side_effect("./lib/utils.zsh"))
        .add_import(ImportSpec::side_effect("./lib/config.zsh"))
        .build()
        .unwrap();
    assert_eq!(
        import_only.render(80).unwrap(),
        "source \"./lib/config.zsh\"\nsource \"./lib/utils.zsh\"\n"
    );

    let func = FunSpec::builder("status")
        .doc("Print Zsh status.")
        .suffix("# prompt-safe")
        .body(
            sigil_quote!(Zsh {
                print -r -- $S("100% ok")
            })
            .unwrap(),
        )
        .build()
        .unwrap();

    for (lang, indent) in [
        (Zsh::new(), "    "),
        (Zsh::new().with_indent("  "), "  "),
        (Zsh::new().with_indent("\t"), "\t"),
    ] {
        let rendered = FileSpec::builder_with("status.zsh", lang)
            .add_function(func.clone())
            .build()
            .unwrap()
            .render(40)
            .unwrap();
        assert_eq!(
            rendered,
            format!(
                "# Print Zsh status.\n\
                 function status() {{ # prompt-safe\n\
                 {indent}print -r -- \"100%% ok\"\n\
                 }}\n"
            )
        );
    }
}

#[test]
fn quoted_zsh_arrays_parameter_flags_chains_and_control_flow() {
    let targets = [
        "very_long_first_target",
        "very_long_second_target",
        "very_long_third_target",
    ];
    let block = sigil_quote!(Zsh {
        emulate -L zsh
        setopt ERR_EXIT PIPE_FAIL
        autoload -Uz add-zsh-hook compinit

        typeset -a ITEMS=(very_long_first_target very_long_second_target very_long_third_target)
        typeset -a LOOPED=($for(target in &targets; separator = " ", trailing = true) { $S(*target) })
        typeset -A MAP=([k]=v [host]=$S("localhost"))
        typeset -A CONFIG=(
            NAME $S("myapp")
            VERSION $S("1.0.0")
        )
        ITEMS+=(extra)
        local lower=$${(L)var}
        local joined=$${(j:,:)arr}
        local sliced=$${arr[2,-1]}
        local globbed=$${~pat}
        local replaced=$${var/old/new}
        local name=$${1:?Usage: $$0 <name>}
        local count=$${2:-1}
        local len=$${#arr[@]}
        print $$((a/b))
        print $$( (x=1) )
        (cmd)

        ls /usr/local/bin
        print $S("hi") >/dev/null 2>&1
        print $S("hi") 2>|file.txt
        exec 3>&- 4>&-
        read -r line <<<$S("hello")

        cat /etc/hosts | grep -v $S("^#") | sort -u | wc -l
        run_primary |& tee /tmp/run.log | wc -l

        greet() {
            print ok
        }

        function keyword_fn {
            print $S("keyword")
        }

        () {
            print hi
        }

        { cmd1; cmd2; }

        if [[ $$a =~ foo ]]; {
            print $S("matched")
        } elif test -n $${b:-}; {
            print $S("param")
        }

        while [ -f /tmp/lock ]; {
            sleep 1
        }

        until ready; {
            sleep 1
        }

        select item in alpha beta; $comment("menu") {
            print $V("\"$item\"")
            break
        }

        case $V("\"$1\"") in {
            (start | run)
                print $S("starting")
                ;;
            (fall)
                print $S("falling")
                ;&
            (next)
                print $S("testing")
                ;|
            (*)
                print $S("other")
                ;;
        }
    })
    .unwrap();

    let file = FileSpec::builder_with("layout.zsh", Zsh::new())
        .add_code(block)
        .build()
        .unwrap();
    let wide = file.render(100).unwrap();
    let narrow = file.render(38).unwrap();

    assert!(
        wide.contains("typeset -A MAP=([k]=v [host]=\"localhost\")\n"),
        "{wide}"
    );
    assert!(
        wide.contains("typeset -A CONFIG=(\n    NAME \"myapp\"\n    VERSION \"1.0.0\"\n)\n"),
        "{wide}"
    );
    assert!(wide.contains("ITEMS+=(extra)\n"), "{wide}");
    assert!(wide.contains("local lower=${(L)var}\n"), "{wide}");
    assert!(wide.contains("local joined=${(j:,:)arr}\n"), "{wide}");
    assert!(wide.contains("local sliced=${arr[2,-1]}\n"), "{wide}");
    assert!(wide.contains("local globbed=${~pat}\n"), "{wide}");
    assert!(wide.contains("local replaced=${var/old/new}\n"), "{wide}");
    assert!(
        wide.contains("local name=${1:?Usage: $0 <name>}\n"),
        "{wide}"
    );
    assert!(wide.contains("local count=${2:-1}\n"), "{wide}");
    assert!(wide.contains("local len=${#arr[@]}\n"), "{wide}");
    assert!(wide.contains("print $((a / b))\n"), "{wide}");
    assert!(wide.contains("print $( (x=1) )\n"), "{wide}");
    assert!(wide.contains("(cmd)\n"), "{wide}");
    assert!(wide.contains("ls /usr/local/bin\n"), "{wide}");
    assert!(wide.contains("print \"hi\" >/dev/null 2>&1\n"), "{wide}");
    assert!(wide.contains("print \"hi\" 2>|file.txt\n"), "{wide}");
    assert!(wide.contains("exec 3>&- 4>&-\n"), "{wide}");
    assert!(wide.contains("read -r line <<<\"hello\"\n"), "{wide}");
    assert!(wide.contains("greet() {\n    print ok\n}\n"), "{wide}");
    assert!(
        wide.contains("function keyword_fn {\n    print \"keyword\"\n}\n"),
        "{wide}"
    );
    assert!(wide.contains("() {\n    print hi\n}\n"), "{wide}");
    assert!(wide.contains("{\n    cmd1\n    cmd2\n}\n"), "{wide}");
    assert!(wide.contains("if [[ $a =~ foo ]]; then\n"), "{wide}");
    assert!(wide.contains("elif test -n ${b:-}; then\n"), "{wide}");
    assert!(wide.contains("while [ -f /tmp/lock ]; do\n"), "{wide}");
    assert!(wide.contains("until ready; do\n"), "{wide}");
    assert!(
        wide.contains("select item in alpha beta; do # menu\n"),
        "{wide}"
    );
    assert!(
        wide.contains(
            "case \"$1\" in\n(start | run)\n    print \"starting\"\n    ;;\n(fall)\n    print \"falling\"\n    ;&\n(next)\n    print \"testing\"\n    ;|\n(*)\n    print \"other\"\n    ;;\nesac\n"
        ),
        "{wide}"
    );

    assert!(
        narrow.contains(
            "typeset -a ITEMS=(\n    very_long_first_target\n    very_long_second_target\n    very_long_third_target\n)\n"
        ),
        "{narrow}"
    );
    assert!(
        narrow.contains(
            "typeset -a LOOPED=(\n    \"very_long_first_target\"\n    \"very_long_second_target\"\n    \"very_long_third_target\"\n)\n"
        ),
        "{narrow}"
    );
    assert!(
        narrow.contains("cat /etc/hosts |\n    grep -v \"^#\" |\n    sort -u |\n    wc -l\n"),
        "{narrow}"
    );
}
