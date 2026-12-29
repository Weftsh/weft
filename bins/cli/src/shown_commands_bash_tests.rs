//! `shown` held to bash itself: each line below is run in bash, where a stand-in for `weft` writes down what it is
//! given, and the reader has to find those commands with those arguments. Examples written by hand lack what the reader
//! does not know either: #2086 and #2110 each left forms that bash reads otherwise.

use std::collections::BTreeMap;
use std::process::Command;

use weft_testkit::TempDir;

use crate::shown_commands::shown;

/// What stands before a command. A backslash that ends a line takes the command to the next.
const BEFORE: &[&str] = &[
    "",
    "A=1 ",
    r#"A="two words" "#,
    r#"A=1 _b2='two words' C= D+=3 "#,
    "A=$(cat f | head) ",
    r#"A="$(cat "f" | head)" "#,
    "A=`cat f | head` ",
    "A=$(cat f \\\n  | head) ",
    "echo \"$(cat f \\\n  | head)\" && ",
    "echo `cat f \\\n  | head` && ",
    "A=1 \\\n  ",
    "A=1; ",
    ">out ",
    "cd shop && ",
    "cd shop&&",
    "cd shop && \\\n",
    "cd shop; ",
    "cd gone || ",
    "echo key | ",
    "echo key|",
    "echo key | \\\n",
    "echo key 2>&1 | ",
    "echo key > out; ",
    "true;2>errors ",
    "true & ",
    "true; \\\n",
    "# then run \\\n",
    "true # then; weft a\n",
    "echo 'then; weft a' && ",
    r#"echo "then \"; weft a" && "#,
    r"echo then\; weft a; ",
    "weft whoami && ",
    "npx ",
];

/// A command, or what only looks like one.
const COMMANDS: &[&str] = &[
    "weft deploi",
    "weft logs shop --folow",
    "weft logs shop \\\n  --folow",
    "weft logs shop \\\n--folow",
    "weft logs shop\\\n  --folow",
    "weft logs sh\\\nop",
    r"weft logs sh\ op",
    r#"weft logs "two words" 'one'"word" "" ''"#,
    r#"weft run shop "a | b; c && d # e" 'f > "g" \'"#,
    r#"weft run shop "say \"a\" \$A \\ \n""#,
    "weft run shop \"a \\\n  b\"",
    r"weft run shop \| \; \& \> \# \' \\ a\=b",
    "weft env set shop A=1 b#c",
    "weft logs $(cat f | head) --folow",
    r#"weft logs "a $(cat f) b" `cat f`"#,
    "weft env set shop KEY \"$(cat f \\\n  | head)\" --dry-rn",
    "weft logs $(cat f \\\n  | head \\\n  | cat) --folow",
    "weft logs `cat f \\\n  | head` --folow",
    "weft logs 2 a2",
    r"'weft' logs",
    r"\weft logs",
    "echo weft deploi",
    "we ft deploi",
];

/// What stands after it.
const AFTER: &[&str] = &[
    "",
    " 2>&1",
    " 2>errors",
    " 2>errors --late",
    " 2 > out",
    ">out",
    " > out --late",
    " >> out 2>&1",
    " &> out",
    " '2'>out",
    " < f",
    " | cat",
    "|cat --late",
    " 2>&1 | cat",
    " && echo --late",
    "; weft whoami --late",
    " && weft whoami",
    " > out && weft whoami",
    " && \\\nweft whoami",
    "\nweft whoami",
    " \\\n  --late",
    " \\\n  | cat",
    " &",
    " # --late",
    " # \\",
    " \\ ",
    "#late",
];

/// Lines of their own: what stands before or after them would be no shell.
const WHOLE: &[&str] = &[
    "(weft deploi)",
    "(cd shop && weft deploi) && weft whoami --late",
    "(cd shop && \\\nweft logs shop --folow) 2>&1",
    "( cd shop; (weft deploi; weft whoami) | cat )",
    r#"(weft logs "a)" \) $(cat f))"#,
    "`cat f \\\n  | head` weft a; weft deploi",
    "$(cat f \\\n  | head); weft deploi",
];

/// What bash reads otherwise than the reader, and why that may stand. It only shrinks: a line the two agree on fails.
const KNOWN: &[(&str, &str)] = &[
    ("weft", "alone it only names the program"),
    ("A=$(weft deploi)", "`$( … )` is a value, and is not looked into"),
    (
        "if true; then weft deploi; fi",
        "`then`, `do`, `{` and the like are read as the command; no guide has them",
    ),
    ("sudo weft deploi", "what another program starts is that program's to say"),
    (
        "npx a \\\nweft deploi",
        "the line after another program is read by itself, so that nothing hides a command",
    ),
    ("true || weft deploi", "every command is taken to run: a reader copies each"),
    ("weft logs $A", "the reader knows no variable, and leaves its name"),
    ("weft logs {a,b} ~", "nor does it write out braces and `~`; no guide has them"),
    ("weft logs a \\", "a backslash that ends its block waits for a line, and is no argument"),
    ("weft logs [a]", "brackets hold a part that may be left out"),
    ("weft logs <f >out", "`<f >` is a placeholder"),
    ("weft logs $(echo ')') b", "a bracket in quotes ends `$( … )`; no guide has one"),
    ("weft logs $(cat f\n) b", "`$( … )` goes on after a backslash only, as a quote does"),
    (
        "weft logs 'two\nwords'",
        "a quote ends with its line: blocks hold output too, where an apostrophe would hide all that follows",
    ),
    ("cat <<END\nweft deploi\nEND", "a here-document is read as commands, so a script in one is checked too"),
];

/// Every two of the three ways meet, with the third taken in turn. All three at once are ten times as many lines.
fn lines() -> Vec<String> {
    let known = KNOWN.iter().map(|(line, _)| line);
    let mut lines: Vec<String> = known.chain(WHOLE).map(|line| (*line).to_owned()).collect();
    let nth = |ways: &[&'static str], nth: usize| ways[nth % ways.len()];
    for (b, before) in BEFORE.iter().enumerate() {
        for (c, command) in COMMANDS.iter().enumerate() {
            lines.push(format!("{before}{command}{}", nth(AFTER, b + c)));
        }
        for (a, after) in AFTER.iter().enumerate() {
            lines.push(format!("{before}{}{after}", nth(COMMANDS, a + b)));
        }
    }
    for (c, command) in COMMANDS.iter().enumerate() {
        for (a, after) in AFTER.iter().enumerate() {
            lines.push(format!("{}{command}{after}", nth(BEFORE, a + c)));
        }
    }
    lines
}

/// The commands of `weft` that bash runs for each of `lines`. Nothing here is newer than the bash 3.2 of a Mac.
fn in_bash(lines: &[String]) -> Vec<Vec<Vec<String>>> {
    let root = TempDir::new("cli-shown-commands");
    let script = r#"
        mkdir shop calls && echo 1 > f && echo 1 > shop/f || exit 1
        root=$PWD line=0
        weft() { printf '%s\0' weft "$@" $'\n' >> "$root/calls/$line"; }
        sudo() { "$@"; }
        npx() { :; }
        we() { :; }
        cat() { echo 1; }
        head() { read -r first && echo "$first"; }
        while IFS= read -r -d '' code <&3; do
            (eval "$code"; wait) 3<&- </dev/null >/dev/null 2>&1
            line=$((line + 1))
        done 3< lines
        echo "$line"
    "#;
    std::fs::write(root.path().join("lines"), lines.join("\0") + "\0").unwrap();
    std::fs::write(root.path().join("script"), script).unwrap();
    let ran = Command::new("bash")
        .env("LC_ALL", "C")
        .env_remove("A")
        .arg("script")
        .current_dir(root.path())
        .output()
        .unwrap();
    assert_eq!(String::from_utf8_lossy(&ran.stdout).trim(), lines.len().to_string(), "{ran:?}");
    let calls = |line| std::fs::read_to_string(root.path().join(format!("calls/{line}"))).unwrap_or_default();
    let words = |call: &str| call.split_terminator('\0').map(str::to_owned).collect();
    (0..lines.len()).map(|line| calls(line).split_terminator("\n\0").map(words).collect()).collect()
}

#[test]
fn a_block_shows_the_commands_bash_runs_with_the_arguments_bash_gives_them() {
    let lines = lines();
    let in_bash = in_bash(&lines);
    let mut known: BTreeMap<&str, &str> = KNOWN.iter().copied().collect();
    let mut wrong = Vec::new();
    for (line, bash) in lines.iter().zip(&in_bash) {
        let block = shown(&format!("```sh\n{line}\n```\n"));
        let read: Vec<_> = block.iter().map(|shown| shown.words().to_vec()).collect();
        if read != *bash && known.remove(line.as_str()).is_none() {
            wrong.push(format!("{line}\n    bash:   {bash:?}\n    reader: {read:?}"));
        }
    }
    assert!(
        wrong.is_empty(),
        "{} of {} lines are read otherwise than bash reads them. Mend shown_commands.rs, not the list KNOWN:\n{}",
        wrong.len(),
        lines.len(),
        wrong.join("\n")
    );
    assert!(known.is_empty(), "bash and the reader agree on these now: take them out of KNOWN: {known:?}");
    let ran = in_bash.iter().filter(|calls| !calls.is_empty()).count();
    assert!(ran * 4 > lines.len() * 3, "bash ran `weft` in {ran} of {} lines only", lines.len());
}
