//! These make real containers, so they run as root: `cargo xtask` runs them under `sudo` when it is not root,
//! and CI always does. Each test's containers are under a cgroup of their own, removed when it ends.

use std::process::{Command, Stdio};
use std::sync::atomic::AtomicU32;
use std::time::Instant;

use weft_testkit::TempDir;

use super::*;

/// Runs a shell line and waits for it: what the agent's own runner (`weft-adapter-process`) does, short of the log
/// and its own time limit, since an adapter's tests may not use another adapter.
struct Sh;

impl CommandRunner for Sh {
    fn run(&self, spec: &CommandSpec<'_>) -> Result<CommandOutcome, CommandError> {
        let output = Command::new("sh")
            .arg("-c")
            .arg(format!("exec 2>&1\n{}", spec.wrapper.unwrap_or(spec.command)))
            .current_dir(spec.dir)
            .env_clear()
            .env("PATH", std::env::var_os("PATH").unwrap_or_default())
            .envs(spec.env.iter().map(|(k, v)| (k, v)))
            .stdin(Stdio::null())
            .output()
            .unwrap();
        Ok(CommandOutcome {
            succeeded: output.status.success(),
            exit_code: output.status.code(),
            timed_out: false,
            output_tail: String::from_utf8_lossy(&output.stdout).trim().to_owned(),
        })
    }
}

struct Fixture {
    runner: BuildContainers,
    cgroups: String,
    dir: TempDir,
}

impl Drop for Fixture {
    fn drop(&mut self) {
        // Each command's cgroup went with its container; the ones above go now, in every hierarchy.
        let parent = self.cgroups.trim_start_matches('/');
        let roots = std::fs::read_dir("/sys/fs/cgroup").unwrap().flatten().map(|entry| entry.path());
        for root in roots.chain([PathBuf::from("/sys/fs/cgroup")]) {
            drop(std::fs::remove_dir(root.join(parent).join("builds")));
            drop(std::fs::remove_dir(root.join(parent)));
        }
    }
}

fn fixture() -> Fixture {
    static COUNT: AtomicU32 = AtomicU32::new(0);
    assert!(
        Host::probe(Path::new("/var/lib/weft")).root,
        "these tests make containers and run as root: `cargo xtask gates` runs them under sudo"
    );
    let cgroups =
        format!("/weft-tests/builds-{}-{}", std::process::id(), COUNT.fetch_add(1, Ordering::SeqCst));
    let dir = TempDir::new("runc-builds");
    let runner = BuildContainers::new(dir.path().join("containers"), &cgroups, Box::new(Sh)).unwrap();
    Fixture { runner, cgroups, dir }
}

impl Fixture {
    /// A fresh checkout, as the agent clones one: its files are root's.
    fn checkout(&self, revision: &str) -> PathBuf {
        let checkout = self.dir.path().join("builds/prj_1").join(revision);
        std::fs::create_dir_all(checkout.join("app")).unwrap();
        std::fs::write(checkout.join("package.json"), "{\"name\":\"shop\"}\n").unwrap();
        checkout
    }

    fn run_in(&self, checkout: &Path, command: &str, timeout: Duration) -> CommandOutcome {
        let env = [("GREETING".to_owned(), "hello".to_owned())];
        let spec = CommandSpec {
            command,
            dir: checkout,
            checkout,
            env: &env,
            timeout,
            output: None,
            wrapper: None,
            home: None,
            image_root: None,
            toolchain: &[],
        };
        self.runner.run(&spec).unwrap()
    }

    fn run(&self, command: &str) -> CommandOutcome {
        self.run_in(&self.checkout("rev_1"), command, Duration::from_secs(30))
    }

    /// Nothing of any command is left: no container, bundle or `/tmp`.
    fn left(&self) -> Vec<String> {
        let containers = cli::list(&self.runner.state()).unwrap().into_keys();
        let folders = ["bundles", "scratch"].into_iter().flat_map(|folder| {
            std::fs::read_dir(self.runner.dir.join(folder))
                .unwrap()
                .flatten()
                .map(|e| e.path().display().to_string())
        });
        containers.chain(folders).collect()
    }
}

#[test]
fn runs_a_command_in_its_checkout_with_its_variables_as_nobody_who_is_given_the_checkout() {
    let fixture = fixture();
    let checkout = fixture.checkout("rev_1");
    let outcome = fixture.run_in(
        &checkout,
        "echo \"$GREETING from $(id -u)\"; cat package.json; echo built > app/out.txt; echo kept > \"$HOME/.npmrc\" && cat \"$HOME/.npmrc\"",
        Duration::from_secs(30),
    );
    assert!(outcome.succeeded, "{}", outcome.output_tail);
    assert_eq!(outcome.output_tail, "hello from 65534\n{\"name\":\"shop\"}\nkept");
    for made in [checkout.join("app/out.txt"), checkout.join("package.json"), checkout.clone()] {
        assert_eq!(std::fs::metadata(&made).unwrap().uid(), 65_534, "{}", made.display());
    }
    assert_eq!(fixture.left(), Vec::<String>::new());
}

#[test]
fn a_build_cannot_read_the_agents_token_another_build_or_the_agents_data() {
    let fixture = fixture();
    let token = fixture.dir.path().join("etc-weft/agent.env");
    std::fs::create_dir_all(token.parent().unwrap()).unwrap();
    std::fs::write(&token, "WEFT_AGENT_TOKEN=the-agents-own").unwrap();
    let other = fixture.dir.path().join("builds/prj_2/rev_9");
    std::fs::create_dir_all(&other).unwrap();
    std::fs::write(other.join(".env"), "SECRET=another-projects").unwrap();
    let state = fixture.runner.state();
    let outcome = fixture.run(&format!(
        "cat {} {}/.env; ls /etc/weft {}; echo done",
        token.display(),
        other.display(),
        state.display()
    ));
    let said = outcome.output_tail;
    assert!(!said.contains("the-agents-own") && !said.contains("another-projects"), "{said}");
    assert_eq!(said.matches("No such file or directory").count(), 4, "{said}");
    assert!(said.ends_with("done"), "{said}");
}

#[test]
fn a_build_sees_only_its_own_processes_and_has_no_privileges() {
    let fixture = fixture();
    let outcome = fixture.run(
        "ls /proc | grep -c '^[0-9]'; grep CapEff /proc/self/status; touch /usr/weft-was-here 2>/dev/null || echo read-only",
    );
    let lines: Vec<&str> = outcome.output_tail.lines().collect();
    assert!(lines[0].parse::<u32>().unwrap() < 8, "{lines:?}");
    assert_eq!(lines[1].split_whitespace().nth(1), Some("0000000000000000"));
    assert_eq!(lines[2], "read-only");
}

#[test]
fn stops_a_build_at_its_time_limit_with_everything_it_started() {
    let fixture = fixture();
    let started = Instant::now();
    let outcome =
        fixture.run_in(&fixture.checkout("rev_1"), "sleep 60 & sleep 60; echo never", Duration::from_secs(1));
    assert!(outcome.timed_out && !outcome.succeeded, "{outcome:?}");
    assert!(started.elapsed() < Duration::from_secs(8), "took {:?}", started.elapsed());
    assert_eq!(fixture.left(), Vec::<String>::new());
}

#[test]
fn a_build_that_uses_more_memory_than_it_may_is_stopped_and_says_so() {
    let mut fixture = fixture();
    fixture.runner.limits = AppLimits { memory_mb: 64, ..AppLimits::BUILD };
    let outcome = fixture.run("head -c 400m /dev/zero | tail > /dev/null; exit 1");
    assert!(!outcome.succeeded && !outcome.timed_out);
    assert!(
        outcome.output_tail.ends_with("It used all of the 64 MB of memory a build may use, and was stopped."),
        "{}",
        outcome.output_tail
    );
    let quiet = fixture.run("exit 3");
    assert!(!quiet.output_tail.contains("memory"), "a later failure is not put down to memory");
}

#[test]
fn gives_the_build_its_checkout_but_never_what_a_link_in_it_points_to() {
    let fixture = fixture();
    let outside = fixture.dir.path().join("outside.txt");
    std::fs::write(&outside, "the server's").unwrap();
    std::fs::set_permissions(&outside, std::fs::Permissions::from_mode(0o600)).unwrap();
    let checkout = fixture.checkout("rev_1");
    std::os::unix::fs::symlink(&outside, checkout.join("link")).unwrap();
    let outcome = fixture.run_in(&checkout, "cat link || echo unreadable", Duration::from_secs(30));
    assert!(outcome.output_tail.ends_with("unreadable"), "{}", outcome.output_tail);
    assert_eq!(std::fs::metadata(&outside).unwrap().uid(), 0, "what the link points to stays the server's");
    assert_eq!(std::fs::symlink_metadata(checkout.join("link")).unwrap().uid(), 65_534);
}

#[test]
fn keeps_what_a_build_writes_in_its_home_for_the_next_and_shows_it_no_other_cache() {
    let fixture = fixture();
    let cache = fixture.dir.path().join("cache/prj_1");
    let home = cache.join("production/home");
    std::fs::create_dir_all(&home).unwrap();
    let previews = cache.join("previews/home");
    std::fs::create_dir_all(&previews).unwrap();
    std::fs::write(previews.join("planted"), "from a branch\n").unwrap();
    let run = |revision: &str, command: &str| {
        let checkout = fixture.checkout(revision);
        let spec = CommandSpec {
            command,
            dir: &checkout,
            checkout: &checkout,
            env: &[],
            timeout: Duration::from_secs(30),
            output: None,
            wrapper: None,
            home: Some(&home),
            image_root: None,
            toolchain: &[],
        };
        fixture.runner.run(&spec).unwrap()
    };
    let first =
        run("rev_1", "mkdir -p \"$HOME/.npm\" && echo fetched > \"$HOME/.npm/package\" && echo \"$HOME\"");
    assert_eq!((first.succeeded, first.output_tail.as_str()), (true, home.to_str().unwrap()));
    // As nobody, as the checkout is: the next build, also nobody's, may change it.
    assert_eq!(std::fs::metadata(home.join(".npm/package")).unwrap().uid(), 65_534);
    let planted = previews.join("planted");
    let second = run(
        "rev_2",
        &format!("cat \"$HOME/.npm/package\"; cat {} 2>/dev/null || echo unseen", planted.display()),
    );
    assert_eq!(second.output_tail, "fetched\nunseen", "{}", second.output_tail);
    assert_eq!(fixture.left(), Vec::<String>::new());
}

#[test]
fn runs_a_build_on_the_toolchain_it_is_handed_which_it_may_not_change() {
    let fixture = fixture();
    let node = fixture.dir.path().join("toolchains/node/22.11.0");
    std::fs::create_dir_all(node.join("bin")).unwrap();
    std::fs::write(node.join("bin/node"), "#!/bin/sh\necho v22.11.0\n").unwrap();
    std::fs::set_permissions(node.join("bin/node"), std::fs::Permissions::from_mode(0o755)).unwrap();
    // Every folder above it is the agent's alone: the container is shown the toolchain itself, nothing beside it.
    std::fs::set_permissions(fixture.dir.path(), std::fs::Permissions::from_mode(0o700)).unwrap();
    let checkout = fixture.checkout("rev_1");
    let folders = [node.clone()];
    let spec = CommandSpec {
        command: "node; touch \"$(dirname \"$(command -v node)\")/planted\" 2>/dev/null || echo read-only",
        dir: &checkout,
        checkout: &checkout,
        env: &[],
        timeout: Duration::from_secs(30),
        output: None,
        wrapper: None,
        home: None,
        image_root: None,
        toolchain: &folders,
    };
    let outcome = fixture.runner.run(&spec).unwrap();
    assert_eq!((outcome.succeeded, outcome.output_tail.as_str()), (true, "v22.11.0\nread-only"));
    assert!(!node.join("bin/planted").exists());
    assert_eq!(fixture.left(), Vec::<String>::new());
}

#[test]
fn refuses_a_folder_outside_its_checkout() {
    let fixture = fixture();
    let checkout = fixture.checkout("rev_1");
    let elsewhere = fixture.dir.path().join("elsewhere");
    let spec = CommandSpec {
        command: "true",
        dir: &elsewhere,
        checkout: &checkout,
        env: &[],
        timeout: Duration::from_secs(5),
        output: None,
        wrapper: None,
        home: None,
        image_root: None,
        toolchain: &[],
    };
    assert!(fixture.runner.run(&spec).unwrap_err().reason.contains("not in its checkout"));
}

#[test]
fn checks_that_it_can_run_a_build_and_leaves_nothing_behind() {
    let fixture = fixture();
    assert_eq!(fixture.runner.check(), Ok(()));
    assert_eq!(fixture.left(), Vec::<String>::new());
}

#[test]
fn removes_a_build_an_agent_that_stopped_mid_build_left_running() {
    let fixture = fixture();
    let checkout = fixture.checkout("rev_1");
    let spec = CommandSpec {
        command: "sleep 60",
        dir: &checkout,
        checkout: &checkout,
        env: &[],
        timeout: Duration::from_secs(60),
        output: None,
        wrapper: None,
        home: None,
        image_root: None,
        toolchain: &[],
    };
    let (bundle, _) = fixture.runner.prepare("build-left", &spec, NOBODY).unwrap();
    let state = fixture.runner.state();
    let started =
        cli::runc(&state).args(["run", "--detach", "--bundle"]).arg(&bundle).arg("build-left").status();
    assert!(started.unwrap().success());
    assert_eq!(cli::list(&state).unwrap().get("build-left").map(String::as_str), Some("running"));
    let again = BuildContainers::new(&fixture.runner.dir, &fixture.cgroups, Box::new(Sh)).unwrap();
    assert_eq!(cli::list(&again.state()).unwrap().len(), 0);
    assert_eq!(fixture.left(), Vec::<String>::new());
}

#[test]
fn keeps_a_builds_output_and_errors_in_the_order_they_were_written() {
    let fixture = fixture();
    for _ in 0..20 {
        assert_eq!(fixture.run("echo one; echo two >&2; echo three").output_tail, "one\ntwo\nthree");
    }
}

/// Its build is the one folder of the server an app may change (decision 0047), even one no build command ran in,
/// which git left the agent's: the app is not root, so the build is handed to the user it runs as.
#[test]
fn an_app_may_change_its_own_build_even_one_left_roots() {
    let fixture = crate::runtime::tests::fixture();
    let said = crate::runtime::tests::output_of(&fixture, "echo kept > notes.txt && cat notes.txt && id -u");
    assert_eq!(said, "kept\n65534\n");
}

#[test]
fn runs_a_command_against_an_image_with_its_filesystem_as_the_root_and_none_of_the_servers() {
    let fixture = fixture();
    let checkout = fixture.checkout("rev_1");
    let root = checkout.join(".weft-image/rootfs");
    crate::image::tests::image_of("/bin/sh", &root);
    // An image of its own `/usr`, as one whose libraries are there has (`ldd` names them there on Ubuntu 26.04).
    std::fs::create_dir_all(root.join("usr/lib")).unwrap();
    let dir = root.join("app");
    std::fs::create_dir_all(&dir).unwrap();
    let env = [("PATH".to_owned(), "/bin".to_owned()), ("GREETING".to_owned(), "hello".to_owned())];
    let spec = CommandSpec {
        command: "echo \"$GREETING from $(pwd)\"; echo made > here.txt; test -e /usr/bin/env || echo none-of-the-servers-programs; test -e /etc/weft || echo no-etc-weft; test -e /package.json || echo no-checkout",
        dir: &dir,
        checkout: &checkout,
        env: &env,
        timeout: Duration::from_secs(30),
        output: None,
        wrapper: None,
        home: None,
        image_root: Some(&root),
        toolchain: &[],
    };
    let outcome = fixture.runner.run(&spec).unwrap();
    assert!(outcome.succeeded, "{}", outcome.output_tail);
    assert_eq!(
        outcome.output_tail,
        "hello from /app\nnone-of-the-servers-programs\nno-etc-weft\nno-checkout"
    );
    assert_eq!(
        std::fs::read_to_string(dir.join("here.txt")).unwrap(),
        "made\n",
        "its copy is its own to change"
    );
    assert_eq!(fixture.left(), Vec::<String>::new());
}

#[test]
fn refuses_an_image_root_outside_its_checkout() {
    let fixture = fixture();
    let checkout = fixture.checkout("rev_1");
    let elsewhere = fixture.dir.path().join("elsewhere");
    std::fs::create_dir_all(&elsewhere).unwrap();
    let spec = CommandSpec {
        command: "true",
        dir: &elsewhere,
        checkout: &checkout,
        env: &[],
        timeout: Duration::from_secs(30),
        output: None,
        wrapper: None,
        home: None,
        image_root: Some(&elsewhere),
        toolchain: &[],
    };
    assert!(fixture.runner.run(&spec).unwrap_err().reason.contains("is not in its checkout"));
}
