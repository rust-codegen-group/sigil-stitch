use sigil_stitch::lang::bash::Bash;
use sigil_stitch::prelude::*;

use crate::shared::shfmt::{ShfmtDialect, assert_shfmt_file, check_shfmt_fixed_point};

fn bash_configs() -> [(&'static str, Bash); 3] {
    [
        ("spaces4", Bash::new()),
        ("spaces2", Bash::new().with_indent("  ")),
        ("tabs", Bash::new().with_indent("\t")),
    ]
}

#[test]
#[ignore = "requires shfmt v3.15.0; run scripts/check-shfmt-shell.sh"]
fn functions_imports_and_headers_are_shfmt_fixed_points() {
    for (style_name, lang) in bash_configs() {
        let indent = lang.indent.clone();
        let import_only = FileSpec::builder_with("imports.bash", lang.clone())
            .add_import(ImportSpec::side_effect("./lib/utils.sh"))
            .add_import(ImportSpec::side_effect("./lib/config.sh"))
            .add_import(ImportSpec::side_effect("./lib/utils.sh"))
            .build()
            .unwrap();
        assert_shfmt_file(
            &import_only,
            &format!("import_only_{style_name}"),
            ShfmtDialect::Bash,
            &indent,
        );

        let header = CodeBlock::of("#!/usr/bin/env bash\nset -euo pipefail", ()).unwrap();

        let log_fn = FunSpec::builder("log_info")
            .doc("Emit an informational log message.")
            .doc("")
            .doc("Arguments: message text.")
            .suffix("# helper")
            .body(
                sigil_quote!(Bash {
                    local msg=$$1
                    echo $V("\"[INFO] ${msg}\"")
                })
                .unwrap(),
            )
            .build()
            .unwrap();

        let deploy_fn = FunSpec::builder("deploy")
            .doc("Deploy the selected target environment.")
            .body(
                sigil_quote!(Bash {
                    local env=$${1:?Usage: $$0 <env>}
                    if [[ -z $V("\"$env\"") ]]; {
                        echo $S("missing env") >&2
                        return 1
                    }
                    log_info $V("\"deploying ${env}\"")
                })
                .unwrap(),
            )
            .build()
            .unwrap();

        let script = FileSpec::builder_with("deploy.bash", lang.clone())
            .header(header)
            .add_import(ImportSpec::side_effect("./lib/common.sh"))
            .add_function(log_fn)
            .add_function(deploy_fn)
            .add_code(
                sigil_quote!(Bash {
                    deploy $V("\"$@\"")
                })
                .unwrap(),
            )
            .build()
            .unwrap();
        assert_shfmt_file(
            &script,
            &format!("functions_script_{style_name}"),
            ShfmtDialect::Bash,
            &indent,
        );
    }
}

#[test]
#[ignore = "requires shfmt v3.15.0; run scripts/check-shfmt-shell.sh"]
fn quoted_bash_arrays_chains_redirections_and_expansions_are_shfmt_fixed_points() {
    for (style_name, lang) in bash_configs() {
        let indent = lang.indent.clone();
        let block = sigil_quote!(Bash {
            #!/usr/bin/env bash
            set -euo pipefail

            ITEMS=()
            SHORT=(one two three)
            declare -a SERVICES=(very_long_first_service very_long_second_service very_long_third_service)
            local -a EXTRA=($S("alpha") $S("beta") $S("gamma") $S("delta"))
            SERVICES+=(extra_service)
            SERVICES+=(very_long_appended_first_service very_long_appended_second_service)
            declare -A MAP=([host]=$S("localhost") [port]=$S("8080"))
            declare -A LONG_MAP=([primary_host]=$S("localhost") [secondary_host]=$S("127.0.0.1") [service_port]=$S("8080"))
            CONFIG=(
                NAME=myapp
                VERSION=1.0.0
                ENV=production
            )
            COMMENTED=(
                $S("first") $comment("one")
                $S("second_longer") $comment("two")
            )
            INLINE_COMMENTED=($S("alpha") $comment("first") $S("beta_longer") $comment("second"))
            VAR+=suffix
            arr[0]+=val

            ls /usr/local/bin
            cat /etc/hosts
            find . -name .gitignore
            git checkout -- file.txt
            echo $S("hi") >/dev/null
            echo $S("hi") >/dev/null 2>&1
            echo $S("hi") 2>&1
            echo $S("hi") 2>/dev/null
            echo $S("hi") 2>err.txt
            echo 2 >out.txt
            echo $S("hi") 1>&2
            echo $S("hi") >&2
            echo $S("hi") &>/dev/null
            echo $S("hi") >>file.log
            echo $S("hi") 2>>err.log
            echo $S("hi") 2>|file.txt
            echo $S("hi") >|file.txt
            read -r line <<<$S("hello world")
            sort <input.txt >output.txt
            exec 3>&- 4>&-
            cmd 2>&- arg
            exec 3<&- 4<&-
            diff <(cat /etc/hosts) <(cat /etc/hosts)

            local name=$${1:?Usage}
            DEFAULT=$${foo:-bar}
            ALT=$${foo:+alt}
            ASSIGN=$${foo:=bar}
            SUB=$${arr:0:3}
            LEN=$${#arr[@]}
            KEYS=$${!arr[@]}
            REPLACED=$${var/old/new}
            echo {a,b}
            echo $$((a / b))
            echo $$((a/b))
            echo $$((a += 1))
            echo $$( (x=1) )
            (cmd)
            : $V("\"${VAR:=default}\"")

            cat /etc/hosts | grep localhost | wc -l
            cat /etc/hosts | grep -v $S("^#") | awk $V("'{print $1}'") | sort -u
            run_primary |& tee /tmp/run.log | wc -l
            test -f /etc/hosts && grep -q localhost /etc/hosts && echo $S("ok")
            grep -q localhost /etc/hosts || echo $S("missing")
            cat /etc/hosts | $comment("read") grep localhost | $comment("filter") wc -l $comment("count")
        })
        .unwrap();

        let file = FileSpec::builder_with("arrays_chains.bash", lang.clone())
            .add_code(block)
            .build()
            .unwrap();
        assert_shfmt_file(
            &file,
            &format!("arrays_chains_{style_name}"),
            ShfmtDialect::Bash,
            &indent,
        );
    }

    let loop_cases: [(&str, &[&str]); 3] = [
        ("loop_empty", &[]),
        ("loop_one", &["very_long_single_service_entry"]),
        (
            "loop_many",
            &[
                "very_long_first_service_entry",
                "very_long_second_service_entry",
                "very_long_third_service_entry",
            ],
        ),
    ];
    for (style_name, lang) in bash_configs() {
        let indent = lang.indent.clone();
        for (label, items) in loop_cases {
            let block = sigil_quote!(Bash {
                ITEMS=($for(item in items; separator = " ", trailing = true) { $S(*item) })
                MIXED=($S("head") $for(item in items; separator = " ") { $N(*item) })
                COMMENTED_MIXED=($S("a") $for(item in items; separator = " ") { $S(*item) } $comment("note"))
                $if(!items.is_empty()) {
                    COMMENTED_LOOP=($for(item in items; separator = " ") { $S(*item) } $comment("note"))
                }
            })
            .unwrap();
            let file = FileSpec::builder_with("array_loops.bash", lang.clone())
                .add_code(block)
                .build()
                .unwrap();
            assert_shfmt_file(
                &file,
                &format!("{label}_{style_name}"),
                ShfmtDialect::Bash,
                &indent,
            );
        }
    }
}

#[test]
#[ignore = "requires shfmt v3.15.0; run scripts/check-shfmt-shell.sh"]
fn quoted_bash_control_flow_functions_and_comments_are_shfmt_fixed_points() {
    for (style_name, lang) in bash_configs() {
        let indent = lang.indent.clone();
        let include_extra = true;
        let targets = ["api", "worker"];
        let block = sigil_quote!(Bash {
            $comment("Control flow and function coverage");
            ping_host() {
                echo ok
            }

            my-func() {
                echo $S("hyphenated")
            }

            function foo {
                echo $S("keyword form")
            }

            { cmd1; cmd2; }

            function run_pipeline() $comment("run stages") {
                cat /etc/hosts | grep -v $S("^#") | sort -u | wc -l
                test -f /etc/hosts && grep -q localhost /etc/hosts && echo $S("found")
            }

            a=1 $comment("short")
            longer_var=2 $comment("long")

            if [[ -f $V("\"$file\"") ]]; $comment("exists") {
                echo $S("found") $comment("hit")
                printf $V("\"%s\\n\"") $V("\"$file\"") $comment("path")
            } elif [[ $$a =~ foo ]]; $comment("regex") {
                echo $S("matched")
            } elif test -n $${b:-}; {
                echo $S("nonempty")
            } elif test -f file_{a,b}; {
                echo $S("glob")
            } elif test -f /tmp/alpha_file && test -f /tmp/beta_file; {
                echo $S("both")
            } else $comment("fallback") {
                echo $S("missing")
            }

            if test -n $${a:-}; {
                echo a
            }

            if test -f /etc/hosts && grep -q localhost /etc/hosts; $comment("chained") {
                echo $S("resolved")
            }

            if ((a + b > 10)); {
                echo $$((a + b))
            }

            for f in *.txt; $comment("glob") {
                echo $V("\"$f\"")
            }

            for ((i = 0; i < 10; i++)); {
                echo $V("\"$i\"")
            }

            while test -f /tmp/lock_file && test -r /tmp/lock_file; $comment("wait") {
                sleep 1
            }

            until test -f /tmp/ready_file && test -r /tmp/ready_file; {
                sleep 1
            }

            select opt in alpha beta gamma; $comment("menu") {
                echo $V("\"$opt\"")
                break
            }

            case $V("\"$1\"") in $comment("dispatch") {
                $comment("start branch");
                (start | restart) $comment("begin")
                    $comment("inside start");
                    start_service
                    ;;
                (fast) echo $S("quick") ;;
                (calc)
                    echo $$((1 + 2))
                    ;;
                (fall)
                    echo $S("falling")
                    ;&
                $if(include_extra) {
                    (cont)
                        echo $S("continuing")
                        ;;&
                }
                $for(target in &targets) {
                    ($N(*target))
                        echo $S(*target)
                        ;;
                }
                (stop)
                    stop_service
                    ;;
                (*)
                    echo $S("usage")
                    ;;
            }

            case $V("\"$2\"") in {
                $L("debug)")
                    set -x
                    ;;
                $L("*)")
                    set +x
                    ;;
            }

            $if(include_extra) {
                $for(target in &targets) {
                    echo $S(*target)
                }
            }
        })
        .unwrap();

        let file = FileSpec::builder_with("control_flow.bash", lang.clone())
            .add_code(block)
            .build()
            .unwrap();
        assert_shfmt_file(
            &file,
            &format!("control_flow_{style_name}"),
            ShfmtDialect::Bash,
            &indent,
        );
    }
}

#[test]
#[ignore = "requires shfmt v3.15.0; run scripts/check-shfmt-shell.sh"]
fn shfmt_oracle_rejects_malformed_and_unformatted_bash() {
    let bash = Bash::new();
    for (label, source) in [
        ("extra_space", "echo  \"hi\"\n"),
        ("missing_indent", "if [ -f x ]; then\necho ok\nfi\n"),
        ("trailing_blank_line", "ITEMS=(a b)\n\n"),
        ("spaced_redirect", "echo \"hi\" > /dev/null\n"),
        ("spaced_fd_redirect", "echo \"hi\" 2> &1\n"),
        (
            "compact_regex_match",
            "if [[ $a =~foo ]]; then\n    echo ok\nfi\n",
        ),
        ("unclosed_if", "if [ -f x ]; then\n    echo ok\n"),
    ] {
        assert!(
            check_shfmt_fixed_point(source, label, ShfmtDialect::Bash, 80, &bash.indent).is_err(),
            "shfmt oracle must fail closed on {label}"
        );
    }
}
