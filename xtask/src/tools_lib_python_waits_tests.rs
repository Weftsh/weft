use super::shape;
use crate::temp_folder::TempFolder;
use crate::test_programs::program;

/// The lines the check finds in a test that is only `text`, with what it says of each.
fn found(text: &str) -> Vec<(usize, String)> {
    let root = TempFolder::new("python-waits");
    std::fs::create_dir_all(root.join("tools/any/deep")).unwrap();
    // Neither is a test of a script.
    std::fs::write(root.join("tools/any/deep/a.py"), "app.wait(5)\n").unwrap();
    std::fs::write(root.join("tools/any/a_test.txt"), "app.wait(5)\n").unwrap();
    std::fs::write(root.join("tools/any/deep/a_test.py"), text).unwrap();
    let found = shape(&root).into_iter().map(|problem| {
        let rest = problem.strip_prefix("tools/any/deep/a_test.py:").unwrap_or_else(|| panic!("{problem}"));
        let (line, said) = rest.split_once(": ").unwrap();
        (line.parse().unwrap(), said.to_owned())
    });
    found.collect()
}

fn lines(text: &str) -> Vec<usize> {
    found(text).into_iter().map(|(line, _)| line).collect()
}

/// The waits of #2380 as they stood, each with its seconds, and beside them what in the same files only looks like one.
#[test]
fn refuses_the_waits_that_gave_a_program_seconds_and_says_how_many() {
    let short = [
        ("for _ in range(100):\n    if not self.alive(pid):\n        return True\n    time.sleep(0.02)", "2"),
        ("self.assertEqual(app.wait(5), -signal.SIGTERM)", "5"),
        (
            "for _ in range(1000):\n    if (self.fake / \"curl-pid\").exists():\n        break\n    time.sleep(0.02)",
            "20",
        ),
        ("self.assertEqual(ran.wait(10), 1)", "10"),
        (
            "for _ in range(100):\n    if subprocess.run([\"kill\", \"-0\", str(started)]).returncode:\n        return\n    time.sleep(0.05)",
            "5",
        ),
        ("for _ in range(50):\n    if not (alive := left()):\n        break\n    SLEEP(0.1)", "5"),
        ("end = time.monotonic() + 30", "30"),
        ("started[1].wait(timeout=30)", "30"),
        ("end = time.monotonic() + 10", "10"),
        ("end = time.monotonic() + (30 if code == 0 else 0)", "30"),
        ("end = time.monotonic() + (30 if up.returncode == 0 else 0)", "30"),
        ("self.assertEqual(holder.wait(timeout=5), 0)", "5"),
        ("until = time.monotonic() + 20", "20"),
    ];
    for (text, seconds) in short {
        let found = found(&format!("def test_it(self):\n    {}\n", text.replace('\n', "\n    ")));
        assert_eq!(found.len(), 1, "{text}: {found:?}");
        assert!(found[0].0 == 2 && found[0].1.contains(&format!("after {seconds} seconds")), "{found:?}");
    }
    let harmless = "import time
for _ in range(ROWS):
    time.sleep(pause)
self.assertLess(time.monotonic() - began, int(limit) + 29)
began = time.monotonic()
self.assertLess(time.monotonic() - began + 5, 20)
mock.patch.object(merge.time, 'monotonic', lambda: CLOCK() + sum(self.slept))
self.addCleanup(lambda: (ran.kill(), ran.wait()))
mock.patch.object(POPEN, 'wait', wait)
for _ in range(100):
    def nap():
        time.sleep(0.02)
        return
says = 'time.monotonic() + 5; app.wait(5)'  # app.wait(5)
";
    assert_eq!(lines(harmless), Vec::<usize>::new());
}

/// The lines of #2381 as they stood: each gives an answer or a program its seconds in an argument.
#[test]
fn refuses_the_timeouts_that_gave_an_answer_or_a_program_seconds() {
    let short = [
        ("connection = http.client.HTTPConnection(\"127.0.0.1\", self.port, timeout=20)", 2, "20"),
        ("connection = http.client.HTTPConnection(\"127.0.0.1\", port, timeout=20)", 2, "20"),
        ("self.sock = socket.create_connection((\"127.0.0.1\", port), timeout=30)", 2, "30"),
        (
            "ran = subprocess.run([\"bash\", \"-c\", script], capture_output=True, text=True, env=env, timeout=30)",
            2,
            "30",
        ),
        (
            "return subprocess.run(\n    [\"python3\", \"-B\", SCRIPT, *args], capture_output=True, text=True, env=env, timeout=30\n)",
            3,
            "30",
        ),
    ];
    for (text, line, seconds) in short {
        let within = |text: &str| format!("def test_it(self):\n    {}\n", text.replace('\n', "\n    "));
        let said = found(&within(text));
        assert_eq!(said.len(), 1, "{text}: {said:?}");
        assert!(said[0].0 == line && said[0].1.contains(&format!("after {seconds} seconds")), "{said:?}");
        let mended = text.replace(&format!("timeout={seconds}"), "timeout=60");
        assert_eq!(found(&within(&mended)), [], "{mended}");
    }
    // The line of the limit is the one that is named, and the one that says why.
    let over_lines = |why: &str, after: &str| {
        format!("ran = run(\n    argv,\n    timeout=5,{why}\n    env=env,\n){after}\n")
    };
    assert_eq!(lines(&over_lines("", "")), [3]);
    assert_eq!(lines(&over_lines("  # short: it never ends", "")), [0; 0]);
    assert_eq!(lines(&over_lines("", "  # short: it never ends")), [3]);
    assert_eq!(lines("sock.settimeout(\n    5\n)\n"), [1]);
    assert_eq!(lines("app.wait(\n    timeout=5\n)\n"), [1]);
}

/// The lines of the scripts' tests that pass a limit on, and what else has the word and is no short limit.
#[test]
fn a_timeout_that_is_none_or_that_a_function_only_takes_passes() {
    let harmless = "def run(self, argv, input=None, timeout=None, **_): pass
def wait(run, timeout=None): pass
def comes(up, *, timeout=None): pass
def slow(argv, timeout, seconds=5, answers=answers, **more): pass
later = lambda up, timeout=90: up
subprocess.run(argv, timeout=None)
subprocess.run(argv, **more)
sock.settimeout(None)
sock.settimeout(60)
sock.gettimeout()
raise subprocess.TimeoutExpired('gh', timeout)
self.run_it('up', within=5)
said = 'run(argv, timeout=5)'  # run(argv, timeout=5)
said, _ = ran.communicate(timeout=within)  # short: what the caller gives
return answers(argv, timeout=timeout, **more)  # short: what the caller gives
";
    assert_eq!(found(harmless), []);
}

#[test]
fn refuses_a_wait_whose_length_it_cannot_read() {
    let unread = [
        "app.wait(limit)",
        "app.wait(timeout=limit)",
        "app.wait(**how)",
        "app.wait(5 if quick else limit)",
        "end = time.monotonic() + limit",
        "end = time.monotonic() + int('90')",
        "for _ in range(tries):\n    if up(): break\n    time.sleep(1)",
        "for _ in range(60.0):\n    if up(): break\n    time.sleep(1)",
        "for _ in range(900):\n    if up(): break\n    time.sleep(pause)",
        "def comes(up, limit=5):\n    end = time.monotonic() + limit",
        "said, _ = ran.communicate(timeout=within)",
        "return answers(argv, timeout=timeout, **more)",
        "run(argv, timeout=int('90'))",
        "run(argv, timeout=60 if slow else limit)",
        "sock.settimeout(limit)",
        "sock.settimeout(*limits)",
        "def comes(up, timeout=LIMIT): pass",
    ];
    for text in unread {
        let found = found(text);
        assert_eq!(found.len(), 1, "{text}: {found:?}");
        assert!(found[0].1.contains("cannot be read here: say it in numbers"), "{found:?}");
    }
    let found = found("app.wait(5\n");
    assert!(found.len() == 1 && found[0].1.contains("its waits cannot be read"), "{found:?}");
}

#[test]
fn only_a_reason_on_its_own_line_lets_a_short_wait_off() {
    for (comment, passes) in [
        ("# short: it never answers, and that is what is tried", true),
        ("#short:why", true),
        ("# short:", false),
        ("# short: ", false),
        ("# short", false),
        ("# not short: why", false),
        ("# a quick one", false),
    ] {
        for wait in [
            "app.wait(5)",
            "end = time.monotonic() + 5",
            "app.wait(limit)",
            "run(timeout=5)",
            "sock.settimeout(5)",
        ] {
            assert_eq!(lines(&format!("{wait}  {comment}\n")).is_empty(), passes, "{wait} {comment}");
        }
        let wait = format!("for _ in range(9):  {comment}\n    if up(): break\n    time.sleep(1)\n");
        assert_eq!(lines(&wait).is_empty(), passes, "{wait}");
    }
    assert_eq!(lines("# short: why\napp.wait(5)\n# short: why\n"), [2]);
    assert_eq!(lines("app.wait(5), '# short: why'\n"), [1]);
    assert_eq!(lines("for _ in range(9):\n    if up(): break\n    time.sleep(1)  # short: why\n"), [1]);
}

/// Each is run by Python itself; `up()` says whether what is waited for has come.
fn spellings() -> Vec<String> {
    let until = "while time.monotonic() < end and not up(): time.sleep(0.5)";
    let mut all = Vec::new();
    for n in [
        "5",
        "59",
        "60",
        "90",
        "0",
        "2 * 30",
        "2 * 29",
        "70 - 20",
        "5.5",
        "(60 if up else 0)",
        "(30 if up else 0)",
    ] {
        all.push(format!("end = time.monotonic() + {n}\n{until}"));
        all.push(format!("end = {n} + time.monotonic()\n{until}"));
        // Python takes one way of an `if`, and the check has to read both.
        if !n.contains("if") {
            all.push(format!("end = time.monotonic() + {n} + 1\n{until}"));
            all.push(format!("end = 1 + (time.monotonic() - 2) + {n}\n{until}"));
        }
        all.push(format!("end = (\n    time.monotonic()\n    + {n}\n)\n{until}"));
        all.push(format!(
            "began = time.monotonic()\nwhile time.monotonic() < began + {n} and not up(): time.sleep(0.5)"
        ));
        all.push(format!("end = time.monotonic()\nend += {n}\n{until}"));
        all.push(format!(
            "app.began = time.monotonic()\nwhile time.monotonic() < app.began + {n} and not up(): time.sleep(0.5)"
        ));
        all.push(format!("app.end = time.monotonic()\napp.end += {n}\nend = app.end\n{until}"));
        all.push(format!("app.tick = time.monotonic\nend = app.tick() + {n}\n{until}"));
        all.push(format!("from time import monotonic\nend = monotonic() + {n}\n{until}"));
        all.push(format!("from time import monotonic as now\nend = now() + {n}\n{until}"));
        all.push(format!("SLEEP, CLOCK = time.sleep, time.monotonic\nend = CLOCK() + {n}\n{until}"));
        all.push(format!("def comes(end):\n    {until}\ncomes(time.monotonic() + {n})"));
        all.push(format!("app.wait({n})"));
        all.push(format!("app.wait(timeout={n})"));
        all.push(format!("(app\n    .wait(\n        {n}))"));
        all.push(format!("app.settimeout({n})"));
        all.push(format!("app.run(timeout={n})"));
        all.push(format!("run = app.run\nrun(\n    timeout=(\n        {n}\n    ),\n)"));
        all.push(format!("def comes(timeout={n}):\n    app.run(timeout)\ncomes()"));
        all.push(format!("def comes(up, *, timeout={n}):\n    app.run(timeout)\ncomes(up)"));
        all.push(format!("comes = lambda timeout={n}: app.run(timeout)\ncomes()"));
    }
    all.extend(
        [
            "app.wait()",
            "app.wait(None)",
            "app.wait(timeout=None)",
            "app.run(timeout=None)",
            "app.settimeout(None)",
        ]
        .map(str::to_owned),
    );
    for times in ["100", "0, 100", "0, 200, 2", "600", "1, 601", "2 * 300", "0"] {
        for body in [
            "    if up(): break\n    time.sleep(0.1)",
            "    if not up():\n        time.sleep(0.1)\n        continue\n    break",
            "    time.sleep(0.05)\n    if up():\n        break\n    time.sleep(0.05)",
            "    try:\n        assert up()\n        break\n    except AssertionError:\n        time.sleep(0.1)",
            "    if up(): break\n    SLEEP(0.1)",
            "    if up(): break\n    for _ in range(2):\n        pass\n    time.sleep(0.1)",
            // Neither of these ends any sooner.
            "    time.sleep(0.1)",
            "    for _ in range(2):\n        break\n    time.sleep(0.1)",
        ] {
            all.push(format!("SLEEP = time.sleep\nfor _ in range({times}):\n{body}"));
        }
        all.push(format!(
            "def comes():\n    for _ in range({times}):\n        if up(): return True\n        time.sleep(0.1)\ncomes()"
        ));
    }
    all
}

/// Runs each wait with a clock of its own that only sleeps move, and prints how long it goes on when what it waits for is
/// never there, and when it is there at once.
const RUNS: &str = r"
import sys, types
for wait in sys.argv[1:]:
    took = []
    for there in (False, True):
        now = [0]
        def sleep(seconds): now[0] += seconds
        def gone(timeout=None): there or sleep(1e9 if timeout is None else timeout)
        time = sys.modules['time'] = types.ModuleType('time')
        time.sleep, time.monotonic = sleep, lambda: now[0]
        exec(wait, dict(time=time, up=lambda: there, app=types.SimpleNamespace(wait=gone, run=gone, settimeout=gone)))
        took.append(now[0])
    print(*took)
";

#[test]
fn refuses_what_python_waits_less_than_a_minute_with() {
    let waits = spellings();
    let output = program("python3").args(["-B", "-c", RUNS]).args(&waits).output().unwrap();
    assert!(output.status.success(), "{}", String::from_utf8_lossy(&output.stderr));
    let took = String::from_utf8(output.stdout).unwrap();
    assert_eq!(took.lines().count(), waits.len());

    // All in one file, as a start of Python for each takes longer than all the rest.
    let (mut text, mut expected, mut of) = (String::new(), Vec::new(), Vec::new());
    for (number, (wait, took)) in waits.iter().zip(took.lines()).enumerate() {
        let (never, at_once) = took.split_once(' ').unwrap();
        let (never, at_once): (f64, f64) = (never.parse().unwrap(), at_once.parse().unwrap());
        if at_once < never && never < 59.999 {
            expected.push(number);
        }
        // In a function each, so that what one names is not taken for another's.
        text.push_str(&format!("def wait_{number}():\n    {}\n", wait.replace('\n', "\n    ")));
        of.resize(text.lines().count() + 1, number);
    }
    let mut refused: Vec<usize> = lines(&text).into_iter().map(|line| of[line]).collect();
    refused.dedup();
    let differs: Vec<_> = (0..waits.len())
        .filter(|number| refused.contains(number) != expected.contains(number))
        .map(|number| &waits[number])
        .collect();
    assert!(differs.is_empty(), "{differs:#?}");
    assert!(
        expected.len() > 60 && waits.len() - expected.len() > 60,
        "{} of {}",
        expected.len(),
        waits.len()
    );
}
