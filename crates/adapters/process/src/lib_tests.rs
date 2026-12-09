use weft_testkit::TempDir;

use super::*;

fn run(command: &str, timeout: Duration) -> CommandOutcome {
    let dir = TempDir::new("shell");
    let env = [("GREETING".to_owned(), "hello".to_owned())];
    let spec = CommandSpec {
        command,
        dir: dir.path(),
        checkout: dir.path(),
        env: &env,
        timeout,
        output: None,
        wrapper: None,
        home: None,
        image_root: None,
        system_root: None,
        toolchain: &[],
        programs: &[],
        reach: &[],
    };
    ShellRunner.run(&spec).unwrap()
}

#[test]
fn gives_a_build_the_home_it_is_handed() {
    let (dir, home) = (TempDir::new("shell"), TempDir::new("home"));
    let spec = CommandSpec {
        command: "echo \"$HOME\"",
        dir: dir.path(),
        checkout: dir.path(),
        env: &[],
        timeout: Duration::from_secs(5),
        output: None,
        wrapper: None,
        home: Some(home.path()),
        image_root: None,
        system_root: None,
        toolchain: &[],
        programs: &[],
        reach: &[],
    };
    assert_eq!(ShellRunner.run(&spec).unwrap().output_tail, home.path().display().to_string());
}

/// A toolchain folder with a `bin/node` that says `says`, as Weft keeps one (decision 0090).
pub(crate) fn toolchain(says: &str) -> TempDir {
    let folder = TempDir::new("toolchain");
    std::fs::create_dir_all(folder.path().join("bin")).unwrap();
    let node = folder.path().join("bin/node");
    std::fs::write(&node, format!("#!/bin/sh\necho {says}\n")).unwrap();
    std::fs::set_permissions(&node, std::os::unix::fs::PermissionsExt::from_mode(0o755)).unwrap();
    folder
}

#[test]
fn finds_the_toolchains_programs_before_the_servers_own() {
    let (dir, first, second) = (TempDir::new("shell"), toolchain("v22.11.0"), toolchain("v20.18.1"));
    let folders = [first.path().to_path_buf(), second.path().to_path_buf()];
    let spec = CommandSpec {
        command: "node && echo \"$PATH\"",
        dir: dir.path(),
        checkout: dir.path(),
        env: &[],
        timeout: Duration::from_secs(5),
        output: None,
        wrapper: None,
        home: None,
        image_root: None,
        system_root: None,
        toolchain: &folders,
        programs: &[],
        reach: &[],
    };
    let outcome = ShellRunner.run(&spec).unwrap();
    let (said, path) = outcome.output_tail.split_once('\n').unwrap();
    assert_eq!(said, "v22.11.0");
    let expected = format!("{}/bin:{}/bin:", first.path().display(), second.path().display());
    assert!(path.starts_with(&expected), "{path}");
    assert!(path.len() > expected.len(), "the agent's own PATH follows: {path}");
}

/// As Vercel's builds have them (`getNodeBinPaths`): a program a dependency installed, by its name alone, before the
/// toolchain's of the same name.
#[test]
fn finds_the_dependencies_programs_before_the_toolchains() {
    let (dir, node) = (TempDir::new("shell"), toolchain("the toolchain"));
    let bin = dir.path().join("node_modules/.bin");
    std::fs::create_dir_all(&bin).unwrap();
    for (name, says) in [("storybook", "storybook 7.6.20"), ("node", "a dependency")] {
        std::fs::write(bin.join(name), format!("#!/bin/sh\necho {says}\n")).unwrap();
        std::fs::set_permissions(bin.join(name), std::os::unix::fs::PermissionsExt::from_mode(0o755))
            .unwrap();
    }
    let (folders, programs) = ([node.path().to_path_buf()], [bin]);
    let spec = CommandSpec {
        command: "storybook && node",
        dir: dir.path(),
        checkout: dir.path(),
        env: &[],
        timeout: Duration::from_secs(5),
        output: None,
        wrapper: None,
        home: None,
        image_root: None,
        system_root: None,
        toolchain: &folders,
        programs: &programs,
        reach: &[],
    };
    let outcome = ShellRunner.run(&spec).unwrap();
    assert_eq!(outcome.output_tail, "storybook 7.6.20\na dependency");
}

#[test]
fn runs_a_command_in_its_directory_with_its_environment() {
    let outcome = run("echo $GREETING > out.txt && cat out.txt", Duration::from_secs(5));
    assert!(outcome.succeeded);
    assert_eq!((outcome.exit_code, outcome.output_tail.as_str()), (Some(0), "hello"));
}

/// A build runs the repository's commands and every dependency's install scripts: the agent's own
/// environment, its token among it, must not reach them. Every name a build sees is one it was given, one
/// passed through on purpose, or one `sh` sets itself.
#[test]
fn gives_a_build_none_of_the_agents_own_environment() {
    let outcome = run("env", Duration::from_secs(5));
    let names: Vec<&str> = outcome.output_tail.lines().filter_map(|line| line.split('=').next()).collect();
    let allowed = |name: &str| {
        PASSED_THROUGH.contains(&name) || ["GREETING", "PWD", "SHLVL", "_", "OLDPWD"].contains(&name)
    };
    let leaked: Vec<&&str> = names.iter().filter(|name| !allowed(name)).collect();
    assert!(leaked.is_empty(), "the build saw {leaked:?}");
    assert!(names.contains(&"PATH") && names.contains(&"GREETING"), "{names:?}");
}

#[test]
fn reports_a_failing_command_with_the_end_of_its_output() {
    let outcome =
        run("echo building; echo 'error: missing script build' >&2; exit 3", Duration::from_secs(5));
    assert!(!outcome.succeeded && !outcome.timed_out);
    assert_eq!(outcome.exit_code, Some(3));
    assert!(outcome.output_tail.ends_with("error: missing script build"), "{}", outcome.output_tail);
}

#[test]
fn keeps_output_and_errors_in_the_order_they_were_written() {
    for _ in 0..20 {
        let outcome = run("echo one; echo two >&2; echo three", Duration::from_secs(5));
        assert_eq!(outcome.output_tail, "one\ntwo\nthree");
    }
}

#[test]
fn stops_a_command_and_everything_it_started_at_its_time_limit() {
    let started = Instant::now();
    let outcome = run("sleep 5; echo never", Duration::from_millis(200));
    assert!(outcome.timed_out && !outcome.succeeded);
    assert!(started.elapsed() < Duration::from_secs(3));
}

#[test]
fn keeps_only_the_end_of_a_long_output() {
    let outcome = run("seq 1 20000", Duration::from_secs(5));
    assert!(outcome.output_tail.len() <= TAIL_BYTES);
    assert!(outcome.output_tail.ends_with("20000"));
}

#[test]
fn adds_what_a_command_prints_to_its_log_as_it_prints_it() {
    let dir = TempDir::new("shell-log");
    let log = dir.path().join("build.log");
    std::fs::write(&log, "$ npm install\nadded 1 package\n").unwrap();
    let command = "echo started; echo warned >&2; while [ ! -f go ]; do sleep 0.05; done; echo done";
    let spec = CommandSpec {
        command,
        dir: dir.path(),
        checkout: dir.path(),
        env: &[],
        timeout: Duration::from_secs(10),
        output: Some(&log),
        wrapper: None,
        home: None,
        image_root: None,
        system_root: None,
        toolchain: &[],
        programs: &[],
        reach: &[],
    };
    std::thread::scope(|scope| {
        let running = scope.spawn(|| ShellRunner.run(&spec).unwrap());
        let deadline = Instant::now() + Duration::from_secs(5);
        while !std::fs::read_to_string(&log).unwrap().contains("warned") {
            assert!(Instant::now() < deadline, "nothing reached the log while the command ran");
            std::thread::sleep(Duration::from_millis(20));
        }
        std::fs::write(dir.path().join("go"), "").unwrap();
        assert!(running.join().unwrap().succeeded);
    });
    assert_eq!(
        std::fs::read_to_string(&log).unwrap(),
        format!("$ npm install\nadded 1 package\n$ {command}\nstarted\nwarned\ndone\n")
    );
}

/// A command run inside something else (a container) is still named by the repository's own words, in the
/// log and in any error, never by the line that starts the container.
#[test]
fn runs_a_wrapper_in_its_place_but_names_the_command() {
    let dir = TempDir::new("shell-wrapper");
    let log = dir.path().join("build.log");
    let spec = CommandSpec {
        command: "npm run build",
        dir: dir.path(),
        checkout: dir.path(),
        env: &[],
        timeout: Duration::from_secs(5),
        output: Some(&log),
        wrapper: Some("echo from the wrapper"),
        home: None,
        image_root: None,
        system_root: None,
        toolchain: &[],
        programs: &[],
        reach: &[],
    };
    let outcome = ShellRunner.run(&spec).unwrap();
    assert_eq!(outcome.output_tail, "from the wrapper");
    assert_eq!(std::fs::read_to_string(&log).unwrap(), "$ npm run build\nfrom the wrapper\n");
}

#[test]
fn reads_a_log_a_whole_line_at_a_time() {
    let dir = TempDir::new("shell-read");
    let log = dir.path().join("build.log");
    std::fs::write(&log, "one\ntw").unwrap();
    let (read, next) = read_whole_lines(&log, 0);
    assert_eq!((read.as_str(), next), ("one\n", 4));
    std::fs::write(&log, "one\ntwo\n").unwrap();
    assert_eq!(read_whole_lines(&log, next), ("two\n".to_owned(), 8));
    // Started again, shorter: read from its start.
    std::fs::write(&log, "new\n").unwrap();
    assert_eq!(read_whole_lines(&log, 8), ("new\n".to_owned(), 4));
    assert_eq!(read_whole_lines(&dir.path().join("missing.log"), 3), (String::new(), 3));
}
