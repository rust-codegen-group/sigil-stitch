use sigil_stitch::lang::zsh::Zsh;
use sigil_stitch::prelude::*;

use crate::shared::shfmt::{ShfmtDialect, assert_shfmt_file, check_shfmt_fixed_point};

fn zsh_configs() -> [(&'static str, Zsh); 3] {
    [
        ("spaces4", Zsh::new()),
        ("spaces2", Zsh::new().with_indent("  ")),
        ("tabs", Zsh::new().with_indent("\t")),
    ]
}

#[test]
#[ignore = "requires shfmt v3.15.0; run scripts/check-shfmt-shell.sh"]
fn functions_imports_and_headers_are_shfmt_fixed_points() {
    for (style_name, lang) in zsh_configs() {
        let indent = lang.indent.clone();
        let import_only = FileSpec::builder_with("imports.zsh", lang.clone())
            .add_import(ImportSpec::side_effect("./lib/utils.zsh"))
            .add_import(ImportSpec::side_effect("./lib/config.zsh"))
            .add_import(ImportSpec::side_effect("./lib/utils.zsh"))
            .build()
            .unwrap();
        assert_shfmt_file(
            &import_only,
            &format!("import_only_{style_name}"),
            ShfmtDialect::Zsh,
            &indent,
        );

        let header = CodeBlock::of(
            "#!/usr/bin/env zsh\nemulate -L zsh\nsetopt ERR_EXIT PIPE_FAIL",
            (),
        )
        .unwrap();

        let notify_fn = FunSpec::builder("notify_status")
            .doc("Print a formatted Zsh status line.")
            .doc("")
            .doc("Preserves percent escaping for prompt-safe output.")
            .suffix("# status helper")
            .body(
                sigil_quote!(Zsh {
                    print -r -- $S("100% ready")
                })
                .unwrap(),
            )
            .build()
            .unwrap();

        let deploy_fn = FunSpec::builder("deploy")
            .doc("Deploy Zsh services.")
            .body(
                sigil_quote!(Zsh {
                    local name=$${1:?Usage: $$0 <name>}
                    local lower=$${(L)name}
                    print -r -- $V("\"deploying ${lower}\"")
                })
                .unwrap(),
            )
            .build()
            .unwrap();

        let script = FileSpec::builder_with("deploy.zsh", lang.clone())
            .header(header)
            .add_import(ImportSpec::side_effect("./lib/common.zsh"))
            .add_function(notify_fn)
            .add_function(deploy_fn)
            .add_code(
                sigil_quote!(Zsh {
                    deploy $V("\"$@\"")
                })
                .unwrap(),
            )
            .build()
            .unwrap();
        assert_shfmt_file(
            &script,
            &format!("functions_script_{style_name}"),
            ShfmtDialect::Zsh,
            &indent,
        );
    }
}

#[test]
#[ignore = "requires shfmt v3.15.0; run scripts/check-shfmt-shell.sh"]
fn quoted_zsh_arrays_expansions_chains_and_redirections_are_shfmt_fixed_points() {
    for (style_name, lang) in zsh_configs() {
        let indent = lang.indent.clone();
        let block = sigil_quote!(Zsh {
            #!/usr/bin/env zsh
            emulate -L zsh
            setopt ERR_EXIT NO_UNSET PIPE_FAIL
            autoload -Uz add-zsh-hook compinit zmv

            ITEMS=()
            typeset -a TARGETS=(api worker scheduler)
            typeset -a LONG_TARGETS=(very_long_first_target very_long_second_target very_long_third_target)
            TARGETS+=(metrics)
            TARGETS+=(very_long_appended_first_target very_long_appended_second_target)
            typeset -A MAP=([host]=$S("localhost") [port]=$S("8080"))
            typeset -A CONFIG=(
                NAME $S("myapp")
                VERSION $S("1.0.0")
            )
            CONFIG_EQ=(
                NAME=myapp
                VERSION=1.0.0
                ENV=production
            )
            COMMENTED=(
                $S("first") $comment("one")
                $S("second_longer") $comment("two")
            )
            VAR+=suffix

            local lower=$${(L)var}
            local joined=$${(j:,:)arr}
            local sliced=$${arr[2,-1]}
            local globbed=$${~pat}
            local replaced=$${var/old/new}
            local name=$${1:?Usage: $$0 <name>}
            local count=$${2:-1}
            local alt=$${foo:+alt}
            local assigned=$${foo:=bar}
            local sub=$${arr:0:3}
            local len=$${#arr[@]}
            print -r -- $S("progress 100%")
            print $$((a / b))
            print $$((a/b))
            print $$( (x=1) )
            (cmd)

            ls /usr/local/bin
            cat /etc/hosts
            echo $S("hi") >/dev/null 2>&1
            echo $S("hi") 2>/dev/null
            echo $S("hi") 2>err.txt
            echo $S("hi") 1>&2
            echo $S("hi") >&2
            echo $S("hi") &>/dev/null
            echo $S("hi") >>file.log
            echo $S("hi") 2>|file.txt
            exec 3>&- 4>&-
            read -r line <<<$S("hello zsh")

            cat /etc/hosts | grep localhost | wc -l
            cat /etc/hosts | grep -v $S("^#") | awk $V("'{print $1}'") | sort -u
            run_primary |& tee /tmp/run.log | wc -l
            test -f /etc/hosts && grep -q localhost /etc/hosts && print $S("ok")
            grep -q localhost /etc/hosts || print $S("missing")
        })
        .unwrap();

        let file = FileSpec::builder_with("zsh_features.zsh", lang.clone())
            .add_code(block)
            .build()
            .unwrap();
        assert_shfmt_file(
            &file,
            &format!("zsh_features_{style_name}"),
            ShfmtDialect::Zsh,
            &indent,
        );
    }

    let loop_cases: [(&str, &[&str]); 3] = [
        ("loop_empty", &[]),
        ("loop_one", &["very_long_single_target_entry"]),
        (
            "loop_many",
            &[
                "very_long_first_target_entry",
                "very_long_second_target_entry",
                "very_long_third_target_entry",
            ],
        ),
    ];
    for (style_name, lang) in zsh_configs() {
        let indent = lang.indent.clone();
        for (label, items) in loop_cases {
            let block = sigil_quote!(Zsh {
                typeset -a TARGETS=($for(item in items; separator = " ", trailing = true) { $S(*item) })
                typeset -a MIXED=($S("head") $for(item in items; separator = " ") { $N(*item) })
                typeset -a COMMENTED_MIXED=($S("a") $for(item in items; separator = " ") { $S(*item) } $comment("note"))
                $if(!items.is_empty()) {
                    typeset -a COMMENTED_LOOP=($for(item in items; separator = " ") { $S(*item) } $comment("note"))
                }
            })
            .unwrap();
            let file = FileSpec::builder_with("zsh_loops.zsh", lang.clone())
                .add_code(block)
                .build()
                .unwrap();
            assert_shfmt_file(
                &file,
                &format!("{label}_{style_name}"),
                ShfmtDialect::Zsh,
                &indent,
            );
        }
    }
}

#[test]
#[ignore = "requires shfmt v3.15.0; run scripts/check-shfmt-shell.sh"]
fn quoted_zsh_control_flow_functions_and_comments_are_shfmt_fixed_points() {
    for (style_name, lang) in zsh_configs() {
        let indent = lang.indent.clone();
        let block = sigil_quote!(Zsh {
            $comment("Zsh control flow and POSIX functions");
            ping_host() {
                print ok
            }

            my-zsh-func() {
                print $S("hyphenated")
            }

            function foo {
                print $S("keyword form")
            }

            () {
                print hi
            }

            { cmd1; cmd2; }

            function run_checks() $comment("checks") {
                cat /etc/hosts | grep -v $S("^#") | sort -u | wc -l
            }

            a=1 $comment("first")
            longer_name=2 $comment("second")

            if [[ -z $V("\"$ENV\"") ]]; $comment("check env") {
                print -u2 $S("missing ENV")
                return 1
            } elif [[ $$a =~ foo ]]; $comment("regex") {
                print $S("matched")
            } elif test -n $${b:-}; {
                print $S("nonempty")
            } elif [[ $V("\"$ENV\"") == $S("dev") ]]; $comment("dev branch") {
                print $S("development")
            } else $comment("prod branch") {
                print $S("production")
            }

            if test -f /etc/hosts && grep -q localhost /etc/hosts; {
                print $S("resolved")
            }

            for target in $$TARGETS; $comment("iterate") {
                print $V("\"Deploying $target\"")
            }

            for ((i = 1; i <= 5; i++)); {
                print $V("\"$i\"")
            }

            while [ -f /tmp/lock ]; {
                sleep 1
            }

            until ready; {
                sleep 1
            }

            select item in alpha beta gamma; $comment("pick") {
                print $V("\"$item\"")
                break
            }

            case $V("\"$1\"") in $comment("dispatch") {
                (start | run) $comment("begin")
                    print $S("starting")
                    ;;
                (fast) print $S("quick") ;;
                (fall)
                    print $S("falling")
                    ;&
                (test-next)
                    print $S("testing")
                    ;|
                (*)
                    print $S("other")
                    ;;
            }
        })
        .unwrap();

        let file = FileSpec::builder_with("zsh_cf.zsh", lang.clone())
            .add_code(block)
            .build()
            .unwrap();
        assert_shfmt_file(
            &file,
            &format!("zsh_cf_{style_name}"),
            ShfmtDialect::Zsh,
            &indent,
        );
    }
}

#[test]
#[ignore = "requires shfmt v3.15.0; run scripts/check-shfmt-shell.sh"]
fn shfmt_oracle_rejects_malformed_and_unformatted_zsh() {
    let zsh = Zsh::new();
    for (label, source) in [
        ("extra_space", "print  \"hi\"\n"),
        ("missing_indent", "if [[ -f x ]]; then\nprint ok\nfi\n"),
        ("trailing_blank_line", "typeset -a ITEMS=(a b)\n\n"),
        ("spaced_redirect", "print \"hi\" > /dev/null\n"),
        ("spaced_fd_redirect", "print \"hi\" 2> &1\n"),
        (
            "compact_regex_match",
            "if [[ $a =~foo ]]; then\n    print ok\nfi\n",
        ),
        (
            "unclosed_case",
            "case \"$1\" in\nstart)\n    print ok\n    ;;\n",
        ),
    ] {
        assert!(
            check_shfmt_fixed_point(source, label, ShfmtDialect::Zsh, 80, &zsh.indent).is_err(),
            "shfmt oracle must fail closed on {label}"
        );
    }
}
