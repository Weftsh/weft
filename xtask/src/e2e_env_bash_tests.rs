//! `problems_in` held to bash itself: each line below is run in bash, and the check has to refuse exactly those that
//! call `host` where env.sh did not define it (#1599). Examples written by hand lack what the check's reader does not
//! know either: #1584 went through two rounds of them, and each left forms that bash reads otherwise.

use std::collections::BTreeMap;

use super::problems_in;
use crate::temp_folder::TempFolder;
use crate::test_programs::program;

/// Ways to load env.sh, or only to look like it.
const LOADS: &[&str] = &[
    "source tools/e2e/env.sh",
    ". tools/e2e/env.sh",
    "source ./tools/e2e/env.sh",
    r#"source "tools/e2e/env.sh""#,
    "source 'tools/e2e/env.sh'",
    r#"source "$W/tools/e2e/env.sh""#,
    r#"source "$PWD"/tools/e2e/env.sh"#,
    r#"source "$(pwd)/tools/e2e/env.sh""#,
    r"source tools/e2e/env\.sh",
    "source tools/e2e/env.sh >/dev/null",
    ". tools/e2e/env.sh>/dev/null",
    ". tools/e2e/env.sh 2>&1",
    "A=1 source tools/e2e/env.sh",
    "{ source tools/e2e/env.sh; }",
    "if true; then source tools/e2e/env.sh; fi",
    "(source tools/e2e/env.sh)",
    "X=$(source tools/e2e/env.sh; echo $E)",
    "X=`. tools/e2e/env.sh`",
    "source tools/e2e/env.sh.bak",
    "echo source tools/e2e/env.sh",
    "echo 'first; source tools/e2e/env.sh'",
    r#"source "$(host a)/tools/e2e/env.sh""#,
    "true",
];

/// Ways to go on after it.
const JOINS: &[&str] = &["; ", ";", " && ", "&&", " ; true; ", "||exit 1; ", " || exit 1; "];

/// Ways to call `host`, or only to name it.
const CALLS: &[&str] = &[
    "host a",
    "H=$(host a)",
    r#"H="$(host a)""#,
    "H=$( host a )",
    "H=`host a`",
    r#"echo "Host: $(host a)""#,
    r#"echo "Host: `host a`""#,
    r#"echo "$(true; host a)""#,
    r#"echo "a # $(host a)""#,
    "A=1 host a",
    "(host a)",
    "{ host a; }",
    "! host a",
    "time host a",
    "if host a; then true; fi",
    "for h in a b; do host $h; done",
    "true | host a",
    "host a | true",
    "L=($(host a) b)",
    "f() { host a; }; f",
    "echo host a",
    "echo 'x; $(host a)'",
    r#"echo "x; host a""#,
    r#"echo "\$(host a)" 2>/dev/null"#,
    "echo a # $(host a)",
    "echo --host a hostname localhost",
    "L=(host a)",
];

/// The lines that QA and the fixer of #1584 found read wrong, as they wrote them.
const FOUND: &[&str] = &[
    r#"source "tools/e2e/env.sh"; H=$(host a)"#,
    "source 'tools/e2e/env.sh'; H=$(host a)",
    r#"source "$W/tools/e2e/env.sh"; H=$(host a)"#,
    "source tools/e2e/env.sh;H=$(host a)",
    "source tools/e2e/env.sh&&H=$(host a)",
    r#"source "$PWD"/tools/e2e/env.sh; host a"#,
    ". tools/e2e/env.sh>/dev/null; host a",
    "(source tools/e2e/env.sh); host a",
    "X=$(source tools/e2e/env.sh; echo $E); host a",
    r#"source "$(host a)/tools/e2e/env.sh""#,
    "A=1 host a",
    r#"echo "$(true; host a)""#,
];

/// What bash reads otherwise than the check, and why that may stand. It only shrinks: a line the two agree on fails.
const KNOWN: &[(&str, &str)] = &[
    (">/dev/null host a", "a redirection before its command is read as the command; no flow is written so"),
    ("source tools/e2e/env.sh | cat; host a", "a pipe's shells are not told apart; nobody pipes a load"),
    ("source tools/e2e/env.sh & wait; host a", "nor is the shell of a `&`; nobody loads in the background"),
    (
        "command . tools/e2e/env.sh; host a",
        "`command` is read as the command; it refuses, so nothing gets by",
    ),
    (
        "source tools/e2e/env.sh; command host a",
        "`command` runs the program, not env.sh's function; what `command`, `env`, `exec`, `eval` or `bash -c` starts \
         is not looked at, and no flow asks `host` so",
    ),
    (
        "false && source tools/e2e/env.sh; host a",
        "the check takes every command to run, also after `false &&`, in `if false` or in a function nobody calls; \
         whether it does is not asked, and no flow loads env.sh so",
    ),
];

/// Every load meets every call, every load every join, and every join every call. All three ways at once are seven
/// times as many lines.
fn lines() -> Vec<String> {
    let known = KNOWN.iter().map(|(line, _)| line);
    let mut lines: Vec<String> = FOUND.iter().chain(known).map(|line| (*line).to_owned()).collect();
    for (at, load) in LOADS.iter().enumerate() {
        for (nth, call) in CALLS.iter().enumerate() {
            lines.push(format!("{load}{}{call}", JOINS[(at + nth) % JOINS.len()]));
        }
    }
    lines
}

/// Whether each of `lines` called `host` where env.sh had not defined it, as bash runs them: then the program `host`
/// answers, which is first in `PATH` here and leaves a file named after the line.
fn asked_the_program(lines: &[String]) -> Vec<bool> {
    let root = TempFolder::new("e2e-env-bash");
    for folder in ["tools/e2e", "bin", "asked"] {
        std::fs::create_dir_all(root.join(folder)).unwrap();
    }
    std::fs::write(root.join("tools/e2e/env.sh"), "host() { :; }\n").unwrap();
    // There, so that what comes after `&&` runs.
    std::fs::write(root.join("tools/e2e/env.sh.bak"), "").unwrap();
    std::fs::write(root.join("lines"), lines.join("\n") + "\n").unwrap();
    let script = r#"
        printf '#!/bin/sh\n: > "$ASKED/$LINE"\n' > bin/host && chmod +x bin/host || exit 1
        export W=$PWD ASKED=$PWD/asked PATH=$PWD/bin:$PATH LINE=0
        while IFS= read -r line <&3; do
            (eval "$line") 3<&- </dev/null >/dev/null 2>&1
            LINE=$((LINE + 1))
        done 3< lines
        echo "$LINE"
    "#;
    let ran = program("bash").args(["-c", script]).current_dir(&*root).output().unwrap();
    assert_eq!(String::from_utf8_lossy(&ran.stdout).trim(), lines.len().to_string(), "{ran:?}");
    (0..lines.len()).map(|line| root.join(format!("asked/{line}")).exists()).collect()
}

#[test]
fn a_line_is_refused_exactly_when_bash_finds_no_host_from_env_sh() {
    let lines = lines();
    let in_bash = asked_the_program(&lines);
    let mut known: BTreeMap<&str, &str> = KNOWN.iter().copied().collect();
    let mut wrong = Vec::new();
    for (line, asked) in lines.iter().zip(in_bash) {
        let refused = !problems_in("docs/e2e/x.md", &format!("```sh\n{line}\n```\n")).is_empty();
        if refused != asked && known.remove(line.as_str()).is_none() {
            let bash = if asked { "called `host` without env.sh's" } else { "called no `host` but env.sh's" };
            let check = if refused { "refused it" } else { "let it by" };
            wrong.push(format!("`{line}`: bash {bash}, the check {check}"));
        }
    }
    assert!(
        wrong.is_empty(),
        "{} of {} lines are read otherwise than bash reads them. Mend xtask/src/shell_commands.rs, not the list \
         KNOWN:\n{}",
        wrong.len(),
        lines.len(),
        wrong.join("\n")
    );
    assert!(known.is_empty(), "bash and the check agree on these now: take them out of KNOWN: {known:?}");
}
