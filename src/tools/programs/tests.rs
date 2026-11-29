use super::*;

fn p(line: &str) -> Vec<String> {
    programs(line)
}

#[test]
fn a_compound_line_lists_every_program_once() {
    // as written on Max's machine: a `cd`, then a chain, a pipe and a repeated filter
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
    assert_eq!(p("g() { git log -3; }; g"), ["git", "g"]);
    assert_eq!(p("f () { ls; }"), ["ls"]);
    assert_eq!(
        p("for i in 1 2 3; do [ $i = 2 ] && break; echo $i; done"),
        ["echo"]
    );
    assert_eq!(
        p("while true; do sleep 1; continue; done"),
        ["true", "sleep"]
    );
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
    ] {
        let _ = p(line);
    }
}
