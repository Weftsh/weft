use super::refused;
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

/// What stands for the count of the loop.
const TIMES: [&str; 8] = [
    "$(seq 100)",
    "$(seq 1 100)",
    "$( seq 0 2 198 )",
    "`seq 100`",
    "{1..100}",
    "$(seq 600)",
    "$(seq 1 600)",
    "{1..600}",
];

/// What the loop does, with a tenth of a second at each round.
const BODIES: [&str; 26] = [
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
    // None of these waits for a file to be there.
    r#"[ -e "$tmp/port" ] || break; sleep 0.1"#,
    r#"[ ! -e "$tmp/port" ] && break; sleep 0.1"#,
    r#"[ -e "$tmp/port" ] && echo there; sleep 0.1"#,
    r#"[ -e "$tmp/port" ] || echo not there; sleep 0.1"#,
    r#"[ -n "$tmp" ] || break; sleep 0.1"#,
    r#"kill -0 "$$" || break; sleep 0.1"#,
    r#"if [ -e "$tmp/port" ]; then true; else echo no; fi; sleep 0.1"#,
    r#"[ ! -e "$tmp/port" ] || break"#,
    "sleep 0.1",
];

/// Bash itself says which of the loops wait for the file, and how long: each is run with the file and without it, and with
/// a `sleep` that only adds up.
#[test]
fn refuses_what_bash_waits_less_than_a_minute_with() {
    let tmp = TempFolder::new("waits-for-a-file");
    // Every count with one body, and every body with a count on either side of the minute.
    let counts = TIMES.iter().map(|times| (*times, BODIES[0]));
    let bodies = BODIES.iter().flat_map(|body| [("$(seq 100)", *body), ("$(seq 600)", *body)]);
    let loops: Vec<String> = counts
        .chain(bodies)
        .map(|(times, body)| format!("for _ in {times}; do {body}; done").replace("\n; done", "\ndone"))
        .collect();
    let mut script =
        "sleep() { slept=$((slept + 1)); }\ncommand() { \"$@\"; }\nround() { slept=0\n".to_owned();
    script.push_str("trap 'echo \"$slept\" >&3' EXIT; }\n");
    for wait in &loops {
        script.push_str(&format!("rm -f \"$tmp/port\"\n(round\n{wait}\n)\n"));
        script.push_str(&format!("echo 1 >\"$tmp/port\"\n(round\n{wait}\n)\n"));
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

    let mut waits = 0;
    for (wait, slept) in loops.iter().zip(tenths.chunks(2)) {
        let for_the_file = slept[1] < slept[0];
        waits += u32::from(for_the_file);
        let found = refused("tools/a_test.sh", wait);
        assert_eq!(!found.is_empty(), for_the_file && slept[0] < 600, "{slept:?} {wait}: {found:?}");
    }
    assert_eq!(waits, 8 + 17 * 2);
}

#[test]
fn says_that_it_cannot_read_how_long_a_wait_for_a_file_is() {
    for (times, seconds) in
        [("$(seq \"$n\")", "0.1"), ("$(seq 1 $((n * 5)))", "0.2"), ("$(seq 900)", "\"$s\"")]
    {
        let wait =
            format!("for i in {times}; do\n  [ -e \"$tmp/port\" ] && break\n  sleep {seconds}\ndone\n");
        let found = refused("tools/a_test.sh", &wait);
        assert_eq!(found.len(), 1, "{wait}");
        assert!(found[0].starts_with("tools/a_test.sh:1: ") && found[0].contains("in numbers"), "{found:?}");
        let another = wait.replace("[ -e \"$tmp/port\" ]", "kill -0 \"$pid\"");
        assert_eq!(refused("tools/a_test.sh", &another), Vec::<String>::new());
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
