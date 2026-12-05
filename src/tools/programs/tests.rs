use super::*;

fn p(line: &str) -> Vec<String> {
    programs(line).all
}

/// The programs that start a command somewhere in the line.
fn s(line: &str) -> Vec<String> {
    programs(line).starts
}

#[test]
fn a_compound_line_lists_every_program_once() {
    // as agents write it: a `cd`, then a chain, a pipe and a repeated filter
    assert_eq!(
        p("cd /work/app && git status && git diff | head -20"),
        ["git", "head"]
    );
    assert_eq!(p("grep a f | grep b | grep c"), ["grep"]);
    assert_eq!(p("ls; ls -la; ls"), ["ls"]);
    assert_eq!(p("make || echo failed"), ["make", "echo"]);
    assert_eq!(p("a |& b"), ["a", "b"]);
}

#[test]
fn a_redirection_is_not_an_end_of_command_or_a_program() {
    assert_eq!(p("npm run build 2>&1 | tail -5"), ["npm", "tail"]);
    assert_eq!(p("make >out.log 2>&1 &"), ["make"]);
    assert_eq!(p("cargo test &> /dev/null"), ["cargo"]);
    assert_eq!(p("2>/dev/null ls"), ["ls"]);
    assert_eq!(p("> /tmp/x cat y"), ["cat"]);
    assert_eq!(p("sleep 5 & echo hi"), ["sleep", "echo"]);
}

#[test]
fn a_heredoc_body_is_not_a_command() {
    // the naive split counted `EOF`, `import` and `print`
    let line = "cat > /tmp/x.py <<'EOF'\nimport os\nprint(os.getcwd())\nEOF\npython3 /tmp/x.py";
    assert_eq!(p(line), ["cat", "python3"]);
    assert_eq!(p("python3 - <<EOF\nimport json\nEOF"), ["python3"]);
    assert_eq!(p("cat <<-\"END\"\n\tgit push\n\tEND\nls"), ["cat", "ls"]);
    // a heredoc that is never closed swallows the rest, as the shell reads it
    assert_eq!(p("cat <<EOF\nrm -rf x"), ["cat"]);
    // two on one line, and a here-string
    assert_eq!(p("cat <<A <<B\na\nA\nb\nB\nwc"), ["cat", "wc"]);
    assert_eq!(p("grep x <<< \"$y\" | sort"), ["grep", "sort"]);
}

#[test]
fn quotes_hide_separators_and_commands() {
    assert_eq!(p(r#"echo "a && b; c" | wc -l"#), ["echo", "wc"]);
    assert_eq!(p("grep -E 'a|b' file"), ["grep"]);
    assert_eq!(p(r#"python3 -c "import os; print(1)""#), ["python3"]);
    assert_eq!(
        p("python3 -c \"\nimport os\nos.system('ls')\n\"\nwc"),
        ["python3", "wc"]
    );
    assert_eq!(p(r"echo a\;b"), ["echo"]);
    assert_eq!(p("echo 'it''s' ; ls"), ["echo", "ls"]);
}

#[test]
fn a_command_substitution_runs_its_own_program() {
    let mut got = p("echo $(git rev-parse HEAD)");
    got.sort();
    assert_eq!(got, ["echo", "git"]);
    let mut got = p("echo \"v: `date`\" | tr a b");
    got.sort();
    assert_eq!(got, ["date", "echo", "tr"]);
    assert_eq!(p("echo $((1 << 3))"), ["echo"]);
    assert_eq!(p("diff <(sort a) <(sort b)"), ["sort", "diff"]);
    // a command that is only a substitution has no name
    assert_eq!(p("$(which node) x"), ["which"]);
}

#[test]
fn wrappers_pass_the_program_they_run() {
    for (line, want) in [
        ("timeout 30 curl -s x", "curl"),
        ("timeout -s KILL 5 curl x", "curl"),
        ("rtk git log -3", "git"),
        ("rtk bypass cargo test", "cargo"),
        ("rtk proxy git log", "git"),
        ("sudo -u root systemctl restart x", "systemctl"),
        ("sudo -E make install", "make"),
        ("env FOO=1 -i make", "make"),
        ("FOO=1 BAR=2 cargo test", "cargo"),
        ("nohup sleep 5", "sleep"),
        ("time cargo build", "cargo"),
        ("time -p cargo build", "cargo"),
        ("nice -n 10 gzip x", "gzip"),
        ("stdbuf -oL tail -f x", "tail"),
        ("command ls", "ls"),
        ("builtin cd x", "cd"),
        ("noglob rm x", "rm"),
        ("xargs -n 1 -I {} rm {}", "rm"),
        ("xargs -0 wc -l", "wc"),
        ("sudo nice -n 5 time make", "make"),
    ] {
        let want = if want == "cd" { vec![] } else { vec![want] };
        assert_eq!(p(line), want, "{line}");
    }
    assert_eq!(
        p("find . -name '*.rs' | xargs grep -l foo"),
        ["find", "grep"]
    );
    // runners stay programs
    assert_eq!(p("npx prettier --write ."), ["npx"]);
    assert_eq!(p("docker exec web ls"), ["docker"]);
    // a lookup runs nothing
    assert!(p("command -v git").is_empty());
}

#[test]
fn a_function_definition_and_a_loop_exit_are_no_programs() {
    // the call of a function the line defines runs no program of its own
    assert_eq!(p("g() { git log -3; }; g"), ["git"]);
    assert_eq!(p("f () { ls; }"), ["ls"]);
    assert_eq!(
        p("for i in 1 2 3; do [ $i = 2 ] && break; echo $i; done"),
        ["echo"]
    );
    assert_eq!(p("while true; do sleep 1; continue; done"), ["sleep"]);
}

#[test]
fn what_only_changes_directory_or_sets_a_variable_is_no_program() {
    assert!(p("cd /work/app").is_empty());
    assert!(p("cd /a && cd ..").is_empty());
    assert!(p("FOO=1").is_empty());
    assert!(p("export-ish=1; A=b").is_empty());
    assert!(p("").is_empty());
    assert!(p("   \n\n  ").is_empty());
    assert!(p("# only a comment").is_empty());
    assert_eq!(p("# note\nls # why"), ["ls"]);
}

#[test]
fn clauses_start_with_their_command_not_their_keyword() {
    assert_eq!(p("for f in *.md; do wc -l \"$f\"; done"), ["wc"]);
    assert_eq!(
        p("if [ -f x ]; then cat x; else echo no; fi"),
        ["cat", "echo"]
    );
    assert_eq!(p("while read l; do echo $l; done < in"), ["read", "echo"]);
    assert_eq!(p("(cd x && make) | tee log"), ["make", "tee"]);
    assert_eq!(p("{ ls; pwd; }"), ["ls", "pwd"]);
    assert_eq!(p("! grep -q x f"), ["grep"]);
}

#[test]
fn a_path_a_local_script_or_a_long_name_is_a_script() {
    assert_eq!(p("./scripts/e2e.sh --update"), [SCRIPT]);
    assert_eq!(p("/usr/local/bin/tool x"), [SCRIPT]);
    assert_eq!(p("~/bin/run x"), [SCRIPT]);
    assert_eq!(p("run.sh"), [SCRIPT]);
    assert_eq!(p("build.PY"), ["build.PY"]);
    assert_eq!(p(&"a".repeat(33)), [SCRIPT]);
    assert_eq!(p("./a.sh && ./b.sh"), [SCRIPT]);
    // a name with a version, a plus or a dash is a name
    assert_eq!(p("python3.12 -V"), ["python3.12"]);
    assert_eq!(p("g++ x.cc"), ["g++"]);
    assert_eq!(p("docker-compose up"), ["docker-compose"]);
}

#[test]
fn junk_words_are_skipped_not_named() {
    for line in ["$VAR x", "\"$cmd\" x", "*.sh", "-x", "1 << 3", "12", ".."] {
        assert!(p(line).is_empty(), "{line}");
    }
}

#[test]
fn no_argument_path_or_flag_survives() {
    for name in p("cd /secret/place && git -C /secret/repo push https://token@host/x --force | grep -v 'my private text'")
    {
        assert!(
            name.chars()
                .all(|c| c.is_ascii_alphanumeric() || "._+-()".contains(c)),
            "{name}"
        );
        assert!(!name.contains("secret") && !name.contains("token") && !name.contains("private"));
    }
}

#[test]
fn a_line_cut_in_the_middle_of_a_quote_or_a_substitution_does_not_panic() {
    for line in [
        "echo \"abc",
        "echo 'abc",
        "echo $(abc",
        "echo `abc",
        "cat <<",
        "cat <<'",
        "$(",
        "\\",
        "((",
        "echo $((",
        "(( $(date",
        "(( `date",
        "(( \"a",
        "echo $(( 1 + (2 )",
        "x=(",
        "cmd=(git log); \"${cmd[@]}",
    ] {
        let _ = p(line);
    }
    // and every cut of a line that holds arithmetic, an array and a function
    let line = "f() { cmd=(git log); (( n = (1 + $(wc -l < f)) * 2 )); \"${cmd[@]}\"; }; f";
    for end in 0..=line.len() {
        let _ = p(&line[..end]);
    }
}

#[test]
fn a_program_starts_a_command_after_a_separator_and_filters_one_after_a_pipe() {
    // as agents write it: a `cd`, a chain, a pipe, and a command after it
    let line = "cd x && git log | head && cargo test";
    assert_eq!(p(line), ["git", "head", "cargo"]);
    assert_eq!(s(line), ["git", "cargo"]);
    assert_eq!(s("make || echo failed"), ["make", "echo"]);
    assert_eq!(s("sleep 5 & echo hi"), ["sleep", "echo"]);
    assert_eq!(s("ls; pwd"), ["ls", "pwd"]);
    assert_eq!(s("ls\npwd"), ["ls", "pwd"]);
    assert_eq!(s("a | b || c"), ["a", "c"]);
}

#[test]
fn shell_builtins_start_no_program() {
    assert_eq!(
        s("export A=1 && source env.sh && npm test || true"),
        ["npm"]
    );
    assert_eq!(
        s(". ./venv/bin/activate; set -e; python3 -m pytest"),
        ["python3"]
    );
    assert_eq!(p("unset X; pushd d && make; popd"), ["make"]);
}

#[test]
fn a_line_that_is_only_a_pipeline_starts_with_its_first_program() {
    assert_eq!(s("ps aux | grep node | wc -l"), ["ps"]);
    assert_eq!(s("grep a f | grep b | grep c"), ["grep"]);
    assert_eq!(s("make 2>&1 | tail -5"), ["make"]);
    assert_eq!(s("a |& b"), ["a"]);
    // a line break after the pipe goes on with the pipeline
    assert_eq!(s("git log |\n  head"), ["git"]);
    assert_eq!(s("git log\nhead x"), ["git", "head"]);
    assert_eq!(s("cat > /tmp/x <<EOF\nhi\nEOF\nwc x"), ["cat", "wc"]);
}

#[test]
fn a_program_that_starts_a_command_and_filters_another_is_both() {
    let got = programs("git log | head && head -3 x");
    assert_eq!(got.all, ["git", "head"]);
    assert_eq!(got.starts, ["git", "head"]);
    // the pipe first and the start after it make no difference
    assert_eq!(s("git log | head; head x"), ["git", "head"]);
    assert_eq!(s("head x; git log | head"), ["head", "git"]);
}

#[test]
fn a_wrapper_is_taken_off_before_the_command_is_told_from_a_filter() {
    assert_eq!(s("timeout 5 npm test"), ["npm"]);
    assert_eq!(s("sudo -u root systemctl restart x"), ["systemctl"]);
    assert_eq!(s("FOO=1 cargo test | tail"), ["cargo"]);
    assert_eq!(s("git log | timeout 5 head"), ["git"]);
    assert_eq!(s("git ls-files | xargs grep -l foo"), ["git"]);
    assert_eq!(s("git log | rtk head"), ["git"]);
    assert_eq!(s("rtk git log | head"), ["git"]);
}

#[test]
fn a_command_substitution_starts_its_own_command_even_inside_a_pipeline() {
    assert_eq!(s("echo $(git rev-parse HEAD | head -c 7)"), ["git", "echo"]);
    assert_eq!(s("ls | echo $(date)"), ["ls", "date"]);
    assert_eq!(s("diff <(sort a) <(sort b)"), ["sort", "diff"]);
    assert_eq!(s("echo \"v: `date`\" | tr a b"), ["date", "echo"]);
}

#[test]
fn a_clause_or_a_bracket_does_not_hide_the_pipe_that_feeds_a_command() {
    assert_eq!(s("(cd x && make) | tee log"), ["make"]);
    assert_eq!(s("a | (b; c)"), ["a", "c"]);
    assert_eq!(s("cat x | while read l; do echo $l; done"), ["cat", "echo"]);
    assert_eq!(s("{ ls; pwd; } | wc -l"), ["ls", "pwd"]);
    assert_eq!(s("for f in *.md; do wc -l \"$f\"; done | sort"), ["wc"]);
}

#[test]
fn every_start_is_a_program_of_the_line_and_a_line_with_no_program_has_no_start() {
    for line in [
        "cd x && git log | head && cargo test",
        "grep a f | grep b | grep c",
        "a |& b || c & d; e\nf | g",
        "echo $(git log | head) | wc",
        "timeout 5 npm test | tail",
        "cd /a && cd ..",
        "FOO=1",
        "",
        "# only a comment",
        "echo \"abc",
        "$(",
        "ls |",
    ] {
        let got = programs(line);
        assert!(
            got.starts.iter().all(|p| got.all.contains(p)),
            "{line}: {got:?}"
        );
        assert_eq!(got.all.is_empty(), got.starts.is_empty(), "{line}: {got:?}");
    }
}

#[test]
fn the_patterns_of_a_case_arm_are_no_programs_and_its_commands_are() {
    // `NONE)` and `start|stop)` were counted as a program and as a filter
    let line =
        "case \"$x\" in\n  NONE) echo a ;;\n  start|stop) echo b | head ;;\n  *) echo c ;;\nesac";
    assert_eq!(p(line), ["echo", "head"]);
    assert_eq!(s(line), ["echo"]);
    // on one line, with a bracket before the patterns, and the other ends of an arm
    assert_eq!(p("case $x in a) ls;; b) pwd;; esac"), ["ls", "pwd"]);
    assert_eq!(
        p("case $x in (a|b) ls ;& c) pwd ;;& *) wc ;; esac"),
        ["ls", "pwd", "wc"]
    );
    // patterns over several lines, an arm whose commands end with the clause and no `;;`
    assert_eq!(
        p("case $1 in\n  a|\n  b)\n    ls\n    ;;\n  d)\n    pwd\nesac"),
        ["ls", "pwd"]
    );
    // the words after the clause are commands again
    assert_eq!(
        p("case $x in a) ls;; esac; git status && make"),
        ["ls", "git", "make"]
    );
    assert_eq!(
        p("case $x in a) ls;; esac\nfoo | bar"),
        ["ls", "foo", "bar"]
    );
    // inside a clause, after `then`, inside another clause
    assert_eq!(
        p("if make; then case $x in a) ls;; esac; fi"),
        ["make", "ls"]
    );
    assert_eq!(
        p("case $a in x) case $b in y) ls;; z) pwd;; esac ;; w) wc ;; esac; git log"),
        ["ls", "pwd", "wc", "git"]
    );
    // a loop or a function in an arm
    assert_eq!(
        p("case $x in a) for i in 1 2; do rm $i; done ;; b) f() { ls; } ;; esac"),
        ["rm", "ls"]
    );
}

#[test]
fn a_case_clause_in_a_command_substitution_ends_with_its_own_bracket() {
    // the `)` of a pattern is not the end of the substitution
    assert_eq!(
        p("echo $(case $y in a) echo 1;; b) echo 2;; esac) | wc"),
        ["echo", "wc"]
    );
    let mut got = p("x=$(case $(uname) in Darwin) brew list;; Linux) apt list;; esac); ls");
    got.sort();
    assert_eq!(got, ["apt", "brew", "ls", "uname"]);
}

#[test]
fn arithmetic_runs_no_command() {
    assert!(p("((i++))").is_empty());
    assert!(p("(( a = (1 + 2) * 3 ))").is_empty());
    assert_eq!(p("i=0; while ((i < 3)); do ls; ((i++)); done"), ["ls"]);
    assert_eq!(p("for ((i=0; i<3; i++)); do echo $i; done"), ["echo"]);
    assert_eq!(p("if (( x > 5 )); then git push; fi"), ["git"]);
    assert_eq!(p("echo $((1 + 2)) | wc"), ["echo", "wc"]);
    // two groups side by side are not arithmetic
    assert_eq!(p("((cd a && ls) && (cd b && pwd))"), ["ls", "pwd"]);
}

#[test]
fn a_command_substitution_inside_arithmetic_or_a_test_still_runs() {
    assert_eq!(
        p("if (( $(wc -l < f) > 10 )); then head f; fi"),
        ["wc", "head"]
    );
    assert_eq!(
        p("while (( $(jobs -r | wc -l) >= 4 )); do sleep 1; done"),
        ["jobs", "wc", "sleep"]
    );
    assert_eq!(
        p("(( $(date +%s) - start > 60 )) && echo slow"),
        ["date", "echo"]
    );
    // the expansion, the three parts of a for loop, backticks, quotes and groups in it
    assert_eq!(p("echo $(( $(date +%s) - start ))"), ["date", "echo"]);
    assert_eq!(
        p("for (( i=0; i<$(wc -l < f); i++ )); do echo; done"),
        ["wc", "echo"]
    );
    assert_eq!(p("(( `date +%s` > 1 ))"), ["date"]);
    assert_eq!(p("(( \"$(date +%s)\" > 1 )) || ls"), ["date", "ls"]);
    assert_eq!(p("(( n = (1 + $(wc -l < f)) * 3 )); ls"), ["wc", "ls"]);
    assert_eq!(
        p("echo $(( 1 + $(( $(date +%s) * 2 )) ))"),
        ["date", "echo"]
    );
    // `[[ ... ]]`, which may hold `&&` and `||` of its own
    assert_eq!(p("[[ $(wc -l < f) -gt 10 ]] && head f"), ["wc", "head"]);
    assert_eq!(p("[[ -f a && $(stat -c %s a) -gt 5 ]]"), ["stat"]);
    // the words of arithmetic are still no programs, and a shift is no heredoc
    assert!(p("(( total = a + b * 2 ))").is_empty());
    assert_eq!(p("(( x = 1 << 3 ))\nls"), ["ls"]);
    assert_eq!(p("echo $(( 1 << 3 ))\nls"), ["echo", "ls"]);
    assert_eq!(p("(( x = 1 << $(wc -l < f) ))\nls"), ["wc", "ls"]);
}

#[test]
fn the_words_of_an_array_are_values_but_a_substitution_in_it_runs() {
    assert_eq!(
        p("arr=(one two three); echo ${arr[@]} | wc"),
        ["echo", "wc"]
    );
    assert_eq!(p("files=(\n  a\n  b\n)\nls ${files[@]}"), ["ls"]);
    assert_eq!(p("declare -A m=([a]=1 [b]=2); echo ${m[a]}"), ["echo"]);
    assert_eq!(p("local -a x=(a b); wc x"), ["wc"]);
    assert_eq!(p("files=($(ls *.rs)); wc -l ${files[@]}"), ["ls", "wc"]);
    assert_eq!(p("names+=(a b)"), Vec::<String>::new());
    // a group after a word that is no assignment is a subshell
    assert_eq!(p("echo a; (ls | wc)"), ["echo", "ls", "wc"]);
}

#[test]
fn the_call_of_a_function_the_line_defines_is_no_program() {
    assert_eq!(p("die() { echo bad; }\nls || die"), ["echo", "ls"]);
    assert_eq!(p("function g { ls; }\ng"), ["ls"]);
    assert_eq!(p("function h() { git status; }; h | head"), ["git", "head"]);
    // a name that was not defined here is a program, whatever it is called
    assert_eq!(p("g"), ["g"]);
    // a function defined in a substitution of the line does not hide the program of that name
    assert_eq!(p("x=$(f() { ls; }; f); f"), ["ls", "f"]);
}

#[test]
fn command_and_builtin_skip_a_function_of_the_same_name() {
    // the function's own body runs the program it wraps
    assert_eq!(p("git() { command git \"$@\"; }; git status"), ["git"]);
    assert_eq!(
        p("git() { command -p git \"$@\"; }; git log | head"),
        ["git", "head"]
    );
    assert_eq!(p("ls() { builtin ls; }\nls"), ["ls"]);
    assert_eq!(s("git() { command git \"$@\"; }; git status | wc"), ["git"]);
    // the calls of the function itself stay out, and so does a lookup
    assert_eq!(p("git() { echo hi; }; git status"), ["echo"]);
    assert_eq!(p("git() { echo hi; }; time git status"), ["echo"]);
    assert!(p("git() { true; }; command -v git").is_empty());
    // a name that is no function here is a program behind `command` as before
    assert_eq!(p("g() { ls; }; command git status"), ["ls", "git"]);
}

#[test]
fn an_array_the_line_runs_is_read_as_the_words_it_holds() {
    assert_eq!(p("cmd=(git log); \"${cmd[@]}\""), ["git"]);
    assert_eq!(
        p("cmd=(docker run --rm img); ${cmd[@]} | tail"),
        ["docker", "tail"]
    );
    // the other words, here and after it, stay values
    assert_eq!(p("cmd=(git log); \"${cmd[@]}\" --oneline"), ["git"]);
    assert_eq!(p("names=(alice bob); echo \"${names[@]}\""), ["echo"]);
    // `+=` adds to an array and `=` makes it new
    assert_eq!(p("cmd=(git); cmd+=(log); \"${cmd[@]}\""), ["git"]);
    assert_eq!(p("cmd=(git); cmd=(ls); \"${cmd[@]}\""), ["ls"]);
    assert_eq!(p("cmd+=(make); \"${cmd[@]}\" all"), ["make"]);
    // what is before the program in the array is taken off as in any command
    assert_eq!(p("cmd=(sudo -u deploy git pull); \"${cmd[@]}\""), ["git"]);
    assert_eq!(p("cmd=(./run.sh a); \"${cmd[@]}\""), [SCRIPT]);
    // no program: a variable or nothing first, an array not assigned (yet) in the line
    assert!(p("cmd=($GIT log); \"${cmd[@]}\"").is_empty());
    assert!(p("cmd=(); \"${cmd[@]}\"").is_empty());
    assert!(p("\"${cmd[@]}\"").is_empty());
    assert!(p("\"${cmd[@]}\"; cmd=(git)").is_empty());
    // in a group, a pipeline and a substitution, which also holds assignments of its own
    assert_eq!(p("cmd=(git log); (\"${cmd[@]}\") | head"), ["git", "head"]);
    assert_eq!(
        p("cmd=(git log); echo \"$(\"${cmd[@]}\")\""),
        ["git", "echo"]
    );
    assert_eq!(p("x=$(cmd=(git log); \"${cmd[@]}\")"), ["git"]);
}

#[test]
fn heredoc_bodies_quoted_lines_and_continuations_hide_what_looks_like_a_command() {
    // a commit message that holds `)`, `;`, `|` and a word that ends a pattern
    let line = "git commit -m \"fix: parse (case) arms\n\n- NONE) is no program;\n- a | b\n\" \\\n  && git push | tail";
    assert_eq!(p(line), ["git", "tail"]);
    // the same in a heredoc inside a substitution, with an apostrophe and a bracket that never close
    let line = "git commit -m \"$(cat <<'EOF'\nfix: don't break (the NONE) case\n\nSee a|b)\nEOF\n)\" && git status";
    assert_eq!(p(line), ["cat", "git"]);
    // a `)` in a heredoc body (a numbered list) outside quotes ended the substitution there, and the
    // rest of the body, `EOF` with it, was read as commands
    let line = "x=$(cat <<'EOF'\nSteps:\n1) python3 x.py\n2) curl y\nEOF\n); ls";
    assert_eq!(p(line), ["cat", "ls"]);
    // the same for a comment inside a substitution
    assert_eq!(p("x=$(ls # a ) comment\n); wc"), ["ls", "wc"]);
    // a substitution inside double quotes, with quotes of its own
    assert_eq!(p("echo \"$(echo \"a (b\")\" | wc"), ["echo", "wc"]);
    // a line that is cut by a backslash, before a pipe and before a pattern-like word
    assert_eq!(
        p("docker run \\\n  --rm \\\n  image \\\n  | head"),
        ["docker", "head"]
    );
    // an unclosed substitution reads to the end, as the shell would complain about it
    assert_eq!(p("echo $(ls"), ["ls", "echo"]);
}
