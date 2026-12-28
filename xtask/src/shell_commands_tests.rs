use super::{Command, commands};

/// Every command of `code` as `name argument`, what runs inside a command before it.
fn run(code: &str) -> Vec<String> {
    fn walk(commands: &[Command], out: &mut Vec<String>) {
        for command in commands {
            for block in &command.inside {
                walk(&block.commands, out);
            }
            let words = [command.name(), command.argument()];
            let line = words.into_iter().flatten().collect::<Vec<_>>().join(" ");
            if !line.is_empty() {
                out.push(line);
            }
        }
    }
    let mut out = Vec::new();
    walk(&commands(code), &mut out);
    out
}

#[track_caller]
fn runs(code: &str, expected: &[&str]) {
    assert_eq!(run(code), expected, "{code}");
}

#[test]
fn separators_need_no_space() {
    runs("a 1;b 2&&c 3||d 4|e 5&f 6", &["a 1", "b 2", "c 3", "d 4", "e 5", "f 6"]);
    runs("a 2>&1; b 1", &["a 2", "b 1"]);
    runs("a 1>/dev/null", &["a 1"]);
    runs("", &[]);
}

#[test]
fn quotes_are_taken_off_and_hold_no_command() {
    runs(r#"a "x; b 1" 2"#, &["a x; b 1"]);
    runs("a 'x; $(b 1) `c 1`' 2", &["a x; $(b 1) `c 1`"]);
    runs(r#"a "x"'y'z; b 1"#, &["a xyz", "b 1"]);
    runs(r"a \'; b 1", &["a '", "b 1"]);
    runs(r#"a "\"; b 1""#, &[r#"a "; b 1"#]);
    runs(r#"a """#, &["a "]);
}

#[test]
fn substitution_runs_first_also_in_double_quotes() {
    runs("A=$(b 1) c 2", &["b 1", "c 2"]);
    runs("A=$( b 1 )", &["b 1"]);
    runs("a `b 1`", &["b 1", "a "]);
    runs(r#"a "x $(b "1") `c 2`"; d 3"#, &["b 1", "c 2", "a x  ", "d 3"]);
    runs("a <(b 1)", &["b 1", "a <"]);
}

/// The forms #1584's gate has to see `host` after, one by one.
#[test]
fn a_command_follows_do_then_else_brace_bang_and_time() {
    for line in [
        "do host x",
        "then host x",
        "else host x",
        "elif host x",
        "{ host x; }",
        "! host x",
        "time host x",
        "if host x",
        "while host x",
        "until host x",
        "if ! host x",
        "(host x)",
        "A=1 host x",
    ] {
        assert!(run(line).contains(&"host x".to_owned()), "{line} → {:?}", run(line));
    }
    runs("for h in a; do host $h; done", &["for h", "host $h", "done"]);
}

#[test]
fn lists_functions_and_case_patterns_are_no_commands() {
    runs("A=(b 1 $(c 2)); d 3", &["c 2", "d 3"]);
    runs("f() { a 1; }", &["a 1", "}"]);
    runs("case $x in b) a 1 ;; esac", &["a 1", "esac"]);
    runs("b) a 1 ;;", &["a 1"]);
}

#[test]
fn what_is_still_open_ends_with_the_line() {
    for line in ["a 'x", "a \"x", "a $(b 1", "a `b 1", "a (", "a \\", "a \"$(", "é \"ü$(ö 1"] {
        assert!(!commands(line).is_empty(), "{line}");
    }
}
