//! The reader of whole scripts held to bash itself, by `refused_lines`, which looks for a `git commit` among the rest
//! (#2458): the scripts below are run in bash, and the check has to refuse exactly those that ran it.

use crate::asks_bash::Check;
use crate::temp_folder::TempFolder;
use crate::tools_lib::refused_lines;

const COMMITS: &str = "git commit -m x";

/// What may mislead a reader about the command behind it.
const BEGINNINGS: [&str; 23] = [
    "true; ",
    "x=ab; v=${x##* # }; ",
    "echo a;# don't\n",
    "(true)# don't\n",
    CASE_IN_QUOTES,
    "y=1; x=${y#(}\n",
    "echo \"a # b\"; ",
    r"echo it\'s; ",
    BRACKET_IN_A_PATTERN,
    r"echo $'it\'s'; ",
    "cat <<E\ndon't (\nE\n",
    "echo $((1 << 2))\n",
    r"echo \#; ",
    "echo a#b; ",
    "echo 'a\nb'; ",
    "cat <<<\"it's\"; ",
    "cat <(echo \"it's\"); ",
    "x=`echo \"it's\"`; ",
    "a=(1 '2 #' 3); ",
    r#"x="$(echo "$(echo "a'b")")"; "#,
    "cat <<'E'\n$(\nE\n",
    "cat <<-E\n\tit's\n\tE\n",
    "echo \"$'\"; ",
];

/// The two that a Mac's bash 3.2 stops at with a syntax error.
const CASE_IN_QUOTES: &str = "x=\"$(case a in a) echo \"it's\";; esac)\"\n";
const BRACKET_IN_A_PATTERN: &str = "[[ a =~ ^(#) ]] || true; ";

/// Ways to run the command `C`, and in the last seven only to name it.
const WAYS: [&str; 55] = [
    "C",
    "(C)",
    "{ C; }",
    "f() { C; }; f",
    "true && C",
    "A=1 C",
    "if C; then true; fi",
    "bash -c 'C'",
    "bash -c \"C\"",
    "bash -c $'C'",
    "bash -c $\"C\"",
    "bash -c \\\n  'C'",
    "sh -c 'C'",
    "bash -ec 'C'",
    "bash -c -- 'C'",
    "bash -x -c 'C'",
    "bash --norc -c 'C'",
    "bash -o pipefail -c 'C'",
    "\"$BASH\" -c \"C\"",
    "/bin/bash -c 'C'",
    "\"/bin/bash\" -c 'C'",
    "bash 2>/dev/null -c 'C'",
    ">/dev/null bash -c 'C'",
    "env bash -c 'C'",
    "command bash -c 'C'",
    "exec bash -c 'C'",
    "time bash -c 'C'",
    "! bash -c 'C'",
    "bash -c 'true; C'",
    "bash -c \"cd /tmp && C\"",
    "bash -c 'bash -c \"C\"'",
    "bash -c 'true; ''C'",
    "eval C",
    "eval 'C'",
    "eval \"C\"",
    "eval $'C'",
    "trap 'C' EXIT",
    "trap \"C\" EXIT",
    "trap $'C' EXIT",
    "trap -- 'C' EXIT",
    "echo \"$(C)\"",
    "echo `C`",
    "echo \"`C`\"",
    "x=\"$(C)\"",
    "echo \"${zz:-$(C)}\"",
    "cat <<E\n$(C)\nE",
    "bash <<E\nC\nE",
    "bash <<<'C'",
    "echo \"C\"",
    "echo 'C'",
    "echo $'C'",
    "echo '$(C)'",
    "echo \"\\$(C)\"",
    "printf '%s\n' \"run C\"",
    "# C",
];

#[test]
fn a_script_is_refused_exactly_when_bash_runs_its_command() {
    let newer = [CASE_IN_QUOTES, BRACKET_IN_A_PATTERN].map(|begins| format!("{begins}{COMMITS}"));
    let begun = BEGINNINGS.iter().map(|begins| format!("{begins}{COMMITS}"));
    let scripts: Vec<String> = begun.chain(WAYS.iter().map(|way| way.replace('C', COMMITS))).collect();
    let check = Check {
        program: "git",
        reader: "xtask/src/tools_lib_quotes.rs",
        known: &[],
        newer: &newer.each_ref().map(String::as_str),
    };
    let root = TempFolder::new("quotes-bash");
    let problems = check.problems(&scripts.iter().map(String::as_str).collect::<Vec<_>>(), |script| {
        std::fs::write(root.join("a.sh"), script).unwrap();
        !refused_lines(&root, &root).is_empty()
    });
    assert!(problems.is_empty(), "{} of {} scripts:\n{}", problems.len(), scripts.len(), problems.join("\n"));
}
