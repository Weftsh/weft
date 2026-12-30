use super::quotes;

fn refused(rel: &str, text: &str) -> Vec<String> {
    super::refused(rel, &quotes::read(text))
}

use crate::own_tree::file;
use crate::temp_folder::{TempFolder, write_program};
use crate::test_programs::program;

/// The line that gave a stand-in ten seconds to start, which a crowded Mac needs more than (#2353).
const TOO_SHORT: &str = r#"for _ in $(seq 100); do [ ! -e "$tmp/port" ] || break; sleep 0.1; done"#;

#[test]
fn refuses_a_short_wait_for_a_file_in_a_shell_test_by_file_and_line() {
    let found = refused("tools/lib/a_test.sh", &format!("set -eu\n{TOO_SHORT}\ntrue\n{TOO_SHORT}\n"));
    assert_eq!(found.len(), 2, "{found:?}");
    assert!(found[0].starts_with("tools/lib/a_test.sh:2: "), "{found:?}");
    assert!(found[0].contains("after 10 seconds"), "{found:?}");
    assert!(found[1].starts_with("tools/lib/a_test.sh:4: "), "{found:?}");
    assert_eq!(refused("tools/lib/a.sh", TOO_SHORT), Vec::<String>::new());
}

/// `e2e-stop_test.sh:38` and `:46` and `warm_test.sh:129` and `:271` as they were (#2378), and how long each waits.
const WERE: [(&str, &str); 4] = [
    (
        r#"for _ in $(seq 100); do grep -qz e2e-stop_test "/proc/$pid/cmdline" || break; sleep 0.02; done"#,
        "after 2 seconds",
    ),
    (
        r#"for _ in $(seq 100); do kill -0 "$pid" 2>/dev/null || continue 2; sleep 0.02; done"#,
        "after 2 seconds",
    ),
    (
        r#"for _ in {1..200}; do [ "$(cat "$FAKE/goes")" = alone ] || break; sleep 0.05; done ;;"#,
        "after 10 seconds",
    ),
    (r#"flock -w 10 "$tree" true || fail "the download did not end""#, "after 10 seconds"),
];

#[test]
fn refuses_the_short_waits_that_ask_something_else_than_for_a_file() {
    for (was, seconds) in WERE {
        let found =
            refused("tools/lib/a_test.sh", &format!("set -eu\nfor pid in \"$@\"; do\n  {was}\ndone\n"));
        assert_eq!(found.len(), 1, "{was}: {found:?}");
        assert!(found[0].starts_with("tools/lib/a_test.sh:3: ") && found[0].contains(seconds), "{found:?}");
        assert_eq!(refused("tools/lib/a.sh", was), Vec::<String>::new());
    }
    let one_line = format!("for pid in \"$@\"; do {}; done", WERE[1].0);
    assert_eq!(refused("tools/a_test.sh", &one_line).len(), 1);
}

#[test]
fn refuses_a_flock_that_gives_up_in_under_a_minute() {
    for (flock, says) in [
        ("flock --timeout 10 \"$tree\" true", "after 10 seconds"),
        ("flock --timeout=59.5 \"$tree\" true", "after 59.5 seconds"),
        ("flock --wait '10' \"$tree\" true", "after 10 seconds"),
        ("flock -w10 \"$tree\" true", "after 10 seconds"),
        ("flock -xw 10 \"$tree\" true", "after 10 seconds"),
        ("flock -x -E 3 -w 10 \"$tree\" true", "after 10 seconds"),
        ("exec 9<\"$tree\" && /usr/bin/flock -w 10 9", "after 10 seconds"),
        ("if ! command flock 2>/dev/null \\\n  -w 10 9; then exit 1; fi", "after 10 seconds"),
        ("said=$(flock -w 10 9 || echo no)", "after 10 seconds"),
        ("flock -w \"$limit\" \"$tree\" true", "in numbers"),
        ("flock -w 1m \"$tree\" true", "in numbers"),
    ] {
        let found = refused("tools/a_test.sh", &format!("true\n{flock}\n"));
        assert_eq!(found.len(), 1, "{flock}: {found:?}");
        assert!(found[0].starts_with("tools/a_test.sh:2: ") && found[0].contains(says), "{flock}: {found:?}");
    }
    for passes in [
        "flock -w 60 \"$tree\" true",
        "flock --timeout=90 \"$tree\" true",
        "flock -n \"$tree\" true",
        "flock -E 10 \"$tree\" true",
        "flock 8",
        // What `flock` runs has options of its own, and so has what comes after it.
        "flock \"$tree\" grep -w 10 \"$tmp/said\"",
        "flock 8; grep -w 10 \"$tmp/said\"",
        "rm \"$tmp/flock\"\ngrep -w 10 \"$tmp/said\"",
    ] {
        assert_eq!(refused("tools/a_test.sh", passes), Vec::<String>::new(), "{passes}");
    }
}

/// The first two are what the review of #2405 found.
#[test]
fn lets_by_a_flock_that_is_only_text() {
    for passes in [
        r#"grep -qx 'flock -w 10 9' "$tmp/calls""#,
        r#"echo "flock -w 10 gave up""#,
        r#"[ "$(grep -c 'flock -w 10 9' "$tmp/calls")" = 1 ]"#,
        r#"echo "$(date) flock -w 10 gave up""#,
        "echo \"it said:\n  flock -w 10 9\"",
        r#"echo $'it\'s flock -w 10 9'"#,
        r#"echo "${said:-flock -w 10 9}""#,
    ] {
        assert_eq!(refused("tools/a_test.sh", passes), Vec::<String>::new(), "{passes}");
    }
}

/// None of the quotes and brackets before it hides a `flock`, nor do the quotes around a line that a shell is given.
#[test]
fn refuses_a_flock_that_runs_whatever_text_stands_before_it() {
    for flock in [
        r#"echo "don't"; flock -w 10 9"#,
        r#"echo don\'t; flock -w 10 9"#,
        r#"echo $'don\'t'; flock -w 10 9"#,
        r#"x=${y#\'} z="${y:-don't}"; flock -w 10 9"#,
        r#"said="$(echo "a b"; flock -w 10 9 || echo "no")""#,
        r#"said="`flock -w 10 9`""#,
        "cat <<EOF\ndon't\nEOF\nflock -w 10 9",
        "cat <<-'E F' >\"$tmp/x\"\n\tdon't\n\tE F\nflock -w 10 9",
        "echo $((1 << 2)) $(((1 << 2) + 1))\nflock -w 10 9",
        "cat <<<don\\'t\nflock -w 10 9",
        r#"sh -c 'flock -w 10 9'"#,
        r#"/bin/bash -euc "cd x && flock -w 10 9""#,
        r#"trap 'flock -w 10 9' EXIT"#,
        r#"eval "flock -w 10 9""#,
    ] {
        let found = refused("tools/a_test.sh", flock);
        let line = flock.lines().count();
        assert_eq!(found.len(), 1, "{flock}: {found:?}");
        assert!(found[0].starts_with(&format!("tools/a_test.sh:{line}: ")), "{flock}: {found:?}");
    }
}

/// Each was refused before the checks read quotes, and hidden by the first reader of them (#2427).
#[test]
fn refuses_a_flock_whatever_the_reader_of_quotes_makes_of_the_rest() {
    for flock in [
        r#""/usr/bin/flock" -w 10 9"#,
        r#""$dir/flock" -w 10 9"#,
        r#"timeout 90 "$(dirname "$0")/flock" -w 10 9"#,
        r#"'/opt/a b/flock' -w 10 9"#,
        r#""flock" -w 10 9"#,
        "version=${named##* # }\nflock -w 10 9",
        "x=\"a\nb.\" # don't\nflock -w 10 9",
        "x=\"a\n# b\"\nflock -w 10 9",
        "echo a;# don't\nflock -w 10 9",
        "(true)# don't\nflock -w 10 9",
        "f()# don't\n{ :; }\nflock -w 10 9 # it's",
        "((true); true # don't\n)\nflock -w 10 9 # it's",
        "x=`true # don't`\nflock -w 10 9",
        "x=\"$(case a in a) echo \"it's\";; esac)\"\nflock -w 10 9",
        "x=\"$(case a in a) echo \"it's\";; esac)\"\nflock -w 10 9 # it's",
        "x=\"${y#*'\"'}\"\nflock -w 10 9; x=\"${y#*'\"'}\"",
        "bash -c \\\n  'flock -w 10 9'",
        "bash -c -- 'flock -w 10 9'",
        "bash -ce 'flock -w 10 9'",
        "bash -c \"cd '$x;y'; \"'flock -w 10 9'",
        "\"$BASH\" -c 'flock -w 10 9'",
        "/opt/bash-3.2 -c 'flock -w 10 9'",
        "bash 2>&1 -c 'flock -w 10 9'",
        "bash <<<'flock -w 10 9'",
        "su weft -c 'flock -w 10 9'",
        "su weft --command='flock -w 10 9'",
        "trap -- 'flock -w 10 9' EXIT",
        "bash -c $'flock -w 10 9'",
        "bash -c $'it=\\'s\\'; flock -w 10 9'",
        "ssh host 'flock -w 10 9'",
    ] {
        let found = refused("tools/a_test.sh", flock);
        let line = flock.lines().position(|line| line.contains("flock")).unwrap() + 1;
        assert_eq!(found.len(), 1, "{flock}: {found:?}");
        assert!(found[0].starts_with(&format!("tools/a_test.sh:{line}: ")), "{flock}: {found:?}");
    }
}

/// A loop is read up to its own `done`, wherever it stands and whatever comes after it.
#[test]
fn refuses_a_short_loop_whatever_stands_in_it_or_around_it() {
    let short = "for _ in $(seq 10); do v=${line##* # }\n[ -e p ] && break; sleep 0.1; done";
    let bracket = "for _ in $(seq 10); do v=${line#(}; [ -e p ] && break; sleep 0.1; done";
    for short in [short, bracket] {
        for script in [
            short.to_owned(),
            format!("({short})"),
            format!("x=\"$({short})\""),
            format!("sh -c 'set -e; {short}'\necho \"don't\""),
            format!("{short}\necho \"never closed"),
            format!("case a in a) {short};; esac"),
        ] {
            assert_eq!(refused("tools/a_test.sh", &script).len(), 1, "{script}");
        }
    }
}

/// What stands for the count of the loop.
const TIMES: [&str; 11] = [
    "$(seq 100)",
    "$(seq 1 100)",
    "$( seq 0 2 198 )",
    "`seq 100`",
    "{1..100}",
    "$(seq 600)",
    "$(seq 1 600)",
    "{1..600}",
    "$(command seq 100)",
    "$(/usr/bin/seq 100 2>/dev/null)",
    "1 2 3 4 5",
];

/// What the loop does, with a tenth of a second at each round, or six seconds where a round starts a process.
const BODIES: [&str; 59] = [
    r#"[ ! -e "$tmp/port" ] || break; sleep 0.1"#,
    r#"[ ! -f "$tmp/port" ] || break; sleep .1s"#,
    r#"[ -e "$tmp/port" ] && break; sleep 0.1"#,
    r#"test -s "$tmp/port" && break; sleep 0.1"#,
    r#"[[ -f $tmp/port ]] && break; sleep 0.1"#,
    r#"! [ -e "$tmp/port" ] || break; command sleep 0.1"#,
    r#"sleep 0.1; [ ! -e "$tmp/port" ] || { seen=1; break; }"#,
    r#"[ -e "$tmp/port" ] && [ -s "$tmp/port" ] && exit; sleep 0.1"#,
    r#"[ -e "$tmp/port" ] || sleep 0.1"#,
    r#"[ -e "$tmp/port" ] || { sleep 0.1; continue; }; break"#,
    r#"if [ -e "$tmp/port" ]; then seen=1; break; fi; sleep 0.1"#,
    r#"if [ ! -e "$tmp/port" ]; then sleep 0.1; else break; fi"#,
    r#"if [ ! -e "$tmp/port" ]; then true; else break; fi; sleep 0.1"#,
    r#"for x in a b; do echo done; done; [ ! -e "$tmp/port" ] || break; sleep 0.1"#,
    "\n  [ ! -e \"$tmp/port\" ] || break\n  sleep 0.1\n",
    "\n  if [ -f \"$tmp/port\" ]\n  then\n    break\n  fi\n  sleep 0.1\n",
    "\n  [ ! -e \"$tmp/port\" ] ||\n    break\n  sleep 0.1\n",
    // The spellings of #2386.
    r#"[ -e "$tmp/port" ] && break; /bin/sleep 0.1"#,
    r#"[ -e "$tmp/port" ] 2>/dev/null && break; sleep 0.1"#,
    r#"[ -e "$tmp/port" ] >/dev/null 2>&1 && break; sleep 0.1"#,
    r#"([ -e "$tmp/port" ]) && break; sleep 0.1"#,
    r#"[ -e "$tmp/port" ] && break; sleep 0.1 >/dev/null"#,
    r#"[ -e "$tmp/port" ] && break; sleep 0.1>/dev/null 2>&1"#,
    r#"[ -e "$tmp/port" ] && break; sleep "0.1" &>/dev/null"#,
    r#"[ -e "$tmp/port" ] && break; 2>/dev/null LC_ALL=C sleep 0.1"#,
    // Without a way out, it no longer sleeps once the file is there.
    r#"[ -e "$tmp/port" ] 2>/dev/null || sleep 0.1"#,
    r#"([ -e "$tmp/port" ]) || { true; sleep 6; }"#,
    r#"[ -e "$tmp/port" ] && continue; sleep 0.1"#,
    r#"if [ -e "$tmp/port" ]; then true; else sleep 0.1; fi"#,
    // Whatever it asks.
    r#"[ -e "$tmp/port" ] || break; sleep 0.1"#,
    r#"[ ! -e "$tmp/port" ] && break; sleep 0.1"#,
    r#"[ "$(cat "$tmp/port" 2>/dev/null)" != 1 ] || break; sleep 6"#,
    r#"kill -0 "$pid" 2>/dev/null || continue 2; sleep 0.1"#,
    r#"kill -0 "$pid" 2>/dev/null && return; sleep 0.1"#,
    r#"up && exit 0; sleep 0.1"#,
    r#"up && 'break'; \sleep 0.1"#,
    r#"if up; then break; fi; sleep 0.1"#,
    r#"case $pid in "") ;; *) break ;; esac; sleep 0.1"#,
    r#"for x in a b; do ! up || break 2; done; sleep 0.1"#,
    r#"while up; do return; done; sleep 0.1"#,
    // None of these ends or sleeps less for anything that happens.
    r#"[ -e "$tmp/port" ] && echo there; sleep 0.1"#,
    r#"[ -e "$tmp/port" ] || echo not there; sleep 0.1"#,
    r#"if [ -e "$tmp/port" ]; then true; else echo no; fi; sleep 0.1"#,
    r#"for x in a b; do ! up || break; done; sleep 0.1"#,
    r#"for x in a b; do ! up || continue; done; sleep 0.1"#,
    r#"(! up || exit 0); sleep 6"#,
    r#"x=$(! up || exit 0); sleep 6"#,
    r#"echo break; echo x >/dev/null || true; sleep 0.1"#,
    r#"echo x && sleep 0.1"#,
    r#"[ ! -e "$tmp/port" ] || break"#,
    "sleep 0.1",
    // The first two are what the review of #2405 found: a bracket that is only text opens nothing.
    r#"x=${y#(}; [ -e "$tmp/port" ] && break; sleep 0.1"#,
    "\n  : <<EOF\n(\nEOF\n  [ -e \"$tmp/port\" ] && break\n  sleep 0.1\n",
    r#"x=${y#(}; [ -e "$tmp/port" ] && break; case $x in a) ;; esac; sleep 0.1"#,
    "\n  : <<-'E F'\n\tdon't (\n\tE F\n  [ -e \"$tmp/port\" ] && break\n  case $pid in a) ;; esac\n  sleep 0.1\n",
    r#"x="$(echo "(")"; [ -e "$tmp/port" ] && break; sleep 6"#,
    r#"x="${y:-"("}"; [ -e "$tmp/port" ] && break; sleep 0.1"#,
    // Nor does a word that is only text leave the loop.
    "\n  : <<EOF\nbreak\nEOF\n  sleep 0.1\n",
    "\n  x=\"a\n  $(echo \"b\n  break\")\"\n  sleep 6\n",
];

/// Bash itself says which of the loops wait for something, and how long: each is run with the file and without it, and with
/// a `sleep` that only adds up. `up` and `$pid` go by the file too.
#[test]
fn refuses_what_bash_waits_less_than_a_minute_with() {
    let tmp = TempFolder::new("waits-for-something");
    // Every count with one body, and every body with a count on either side of the minute.
    let counts = TIMES.iter().map(|times| (*times, BODIES[0].to_owned()));
    let bodies = BODIES.iter().flat_map(|body| {
        // A minute in few rounds: a Mac's bash took 19 s for 600 of each.
        let [short, long] =
            if body.contains("sleep 6") { ["$(seq 2)", "$(seq 10)"] } else { ["$(seq 100)", "$(seq 40)"] };
        [(short, (*body).to_owned()), (long, body.replace("0.1", "1.5").replace(" .1s", " 1.5s"))]
    });
    let loops: Vec<String> = counts
        .chain(bodies)
        .map(|(times, body)| format!("for _ in {times}; do {body}; done").replace("\n; done", "\ndone"))
        .collect();
    let mut script = "sleep() { case $1 in 6) slept=$((slept + 60)) ;; 1.5*) slept=$((slept + 15)) ;; *) slept=$((slept + 1)) ;; esac; }\n/bin/sleep() { sleep \"$1\"; }\ncommand() { \"$@\"; }\n\
                      up() { [ -e \"$tmp/port\" ]; }\nround() { slept=0\n"
        .to_owned();
    script.push_str("trap 'echo \"$slept\" >&3' EXIT; }\n");
    // All without the file, then all with it: a program that takes it away each time costs more than the loops.
    for happens in ["pid=", "echo 1 >\"$tmp/port\"\npid=$$"] {
        script.push_str(&format!("{happens}\n"));
        for wait in &loops {
            // In a function and in another loop, for `return` and `continue 2`.
            script.push_str(&format!(
                "(round\nwait_for() {{ for one in 1; do\n{wait}\ndone; }}; wait_for\n)\n"
            ));
        }
    }
    let output = program("bash")
        .args(["-c", &format!("exec 3>&1 >/dev/null\n{script}")])
        .env("tmp", &*tmp)
        .output()
        .unwrap();
    assert!(output.stderr.is_empty(), "{}", String::from_utf8_lossy(&output.stderr));
    let tenths: Vec<u32> =
        String::from_utf8(output.stdout).unwrap().lines().map(|line| line.parse().unwrap()).collect();
    assert_eq!(tenths.len(), 2 * loops.len());

    let (mut waits, mut wrong) = (0, Vec::new());
    let (without, with) = tenths.split_at(loops.len());
    for (wait, slept) in loops.iter().zip(without.iter().zip(with)) {
        let for_something = slept.0 != slept.1;
        waits += u32::from(for_something);
        let found = refused("tools/a_test.sh", wait);
        if found.is_empty() == (for_something && *slept.0.max(slept.1) < 600) {
            wrong.push(format!("{slept:?} {wait}: {found:?}"));
        }
    }
    assert!(wrong.is_empty(), "{}", wrong.join("\n"));
    assert_eq!(waits, 11 + 46 * 2);
}

#[test]
fn says_that_it_cannot_read_how_long_a_wait_for_a_file_is() {
    for (times, seconds) in [
        ("in $(seq \"$n\")", "0.1"),
        ("in $(seq 1 $((n * 5)))", "0.2"),
        ("in $(seq 900)", "\"$s\""),
        ("in $(seq 900 | head)", "0.1"),
        ("in 0 $(seq 900)", "0.1"),
        ("in {a..z}", "0.1"),
        // A Mac's bash 3.2 knows no step there, and goes round once.
        ("in {1..1200..2}", "0.1"),
        ("((i = 0; i < 100; i++))", "0.1"),
    ] {
        let i = if times.starts_with("in ") { "i " } else { "" };
        let wait = format!("for {i}{times}; do\n  [ -e \"$tmp/port\" ] && break\n  sleep {seconds}\ndone\n");
        let found = refused("tools/a_test.sh", &wait);
        assert_eq!(found.len(), 1, "{wait}");
        assert!(found[0].starts_with("tools/a_test.sh:1: ") && found[0].contains("in numbers"), "{found:?}");
        let another = wait.replace("[ -e \"$tmp/port\" ]", "kill -0 \"$pid\"");
        assert_eq!(refused("tools/a_test.sh", &another), found);
        // It has no way out, or goes over what was given to it.
        let none = wait.replace("break", "true");
        assert_eq!(refused("tools/a_test.sh", &none), Vec::<String>::new());
        let given = wait.replace(&format!("{i}{times}"), "pid in \"$@\" $(cat \"$tmp/pids\")");
        assert_eq!(refused("tools/a_test.sh", &given), Vec::<String>::new());
    }
    for seconds in ["1m", "0.05 0.05", "1"] {
        let wait = TOO_SHORT.replace("0.1", seconds);
        assert_eq!(refused("tools/a_test.sh", &wait).is_empty(), seconds != "0.05 0.05", "{wait}");
    }
}

/// `mcp-registry_test.sh` with `python3` and `sleep` of ours before the others: what it said, and whether it passed.
/// `SLEPT` is a file for `sleep` to count in.
fn registry_test(python3: &str, sleep: &str) -> (String, bool) {
    let tmp = TempFolder::new("slow-stand-in");
    let real = |name: &str| {
        let found = program("sh").args(["-c", &format!("command -v {name}")]).output().unwrap();
        String::from_utf8(found.stdout).unwrap().trim().to_owned()
    };
    let slept = tmp.join("slept");
    std::fs::write(&slept, "0\n").unwrap();
    for (name, does) in [("python3", python3), ("sleep", sleep)] {
        let text = does.replace("PYTHON3", &real("python3")).replace("SLEEP", &real("sleep"));
        let text = text.replace("SLEPT", &slept.display().to_string());
        write_program(&tmp.join(name), &format!("#!/bin/sh\n{text}\n"));
    }
    let path = format!("{}:{}", tmp.display(), std::env::var("PATH").unwrap());
    let output =
        program("bash").arg(file("tools/lib/mcp-registry_test.sh")).env("PATH", path).output().unwrap();
    (String::from_utf8_lossy(&output.stderr).into_owned(), output.status.success())
}

/// As on the Mac of #2353. No clock runs for the twelve seconds: they are the test's first 120 sleeps of a tenth, and only
/// then does the stand-in start, with the rest of the limit by the real clock.
#[test]
fn the_registry_test_passes_when_its_stand_in_takes_twelve_seconds() {
    let python3 =
        r#"until [ "${n:-0}" -ge 120 ]; do SLEEP 0.05; read -r n <'SLEPT'; done; exec 'PYTHON3' "$@""#;
    let sleep = r#"read -r n <'SLEPT'; echo $((n + 1)) >'SLEPT'; [ "$n" -lt 120 ] || exec 'SLEEP' "$@""#;
    let (said, passed) = registry_test(python3, sleep);
    assert!(passed, "{said}");
}

#[test]
fn the_registry_test_tells_a_stand_in_that_ended_from_one_that_hangs() {
    let (said, passed) = registry_test("exit 3", r#"exec 'SLEEP' "$@""#);
    assert!(!passed && said.contains("the stand-in ended without writing its port"), "{said}");
    let (said, passed) = registry_test("exec 'SLEEP' 600", "true");
    let hangs = "the stand-in still runs, and has not written its port after 60 seconds";
    assert!(!passed && said.contains(hangs), "{said}");
}
