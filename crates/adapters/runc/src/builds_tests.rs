//! These make real containers, so they run as root: `cargo xtask` runs them under `sudo` when it is not root,
//! and CI always does. Each test's containers are under a cgroup of their own, removed when it ends.

use std::process::{Command, Stdio};
use std::sync::atomic::AtomicU32;
use std::time::Instant;

use weft_testkit::TempDir;

use super::*;

/// Runs a shell line and waits for it: what the agent's own runner (`weft-adapter-process`) does, short of the log
/// and its own time limit, since an adapter's tests may not use another adapter.
pub(crate) struct Sh;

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

pub(crate) struct Fixture {
    pub(super) runner: BuildContainers,
    cgroups: String,
    pub(super) dir: TempDir,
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

pub(super) fn fixture() -> Fixture {
    fixture_on(Engine::Runc)
}

/// The same, its commands run by `engine`.
pub(crate) fn fixture_on(engine: Engine) -> Fixture {
    static COUNT: AtomicU32 = AtomicU32::new(0);
    let root = Host::probe(Path::new("/var/lib/weft")).root;
    assert!(root, "these tests make containers and run as root: `cargo xtask gates` runs them under sudo");
    let cgroups =
        format!("/weft-tests/builds-{}-{}", std::process::id(), COUNT.fetch_add(1, Ordering::SeqCst));
    let dir = TempDir::new("runc-builds");
    let runner =
        BuildContainers::with_engine(dir.path().join("containers"), &cgroups, Box::new(Sh), engine).unwrap();
    Fixture { runner, cgroups, dir }
}

impl Fixture {
    /// A fresh checkout, as the agent clones one: its files are root's.
    pub(super) fn checkout(&self, revision: &str) -> PathBuf {
        let checkout = self.dir.path().join("builds/prj_1").join(revision);
        std::fs::create_dir_all(checkout.join("app")).unwrap();
        std::fs::write(checkout.join("package.json"), "{\"name\":\"shop\"}\n").unwrap();
        checkout
    }

    pub(super) fn run_in(&self, checkout: &Path, command: &str, timeout: Duration) -> CommandOutcome {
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
            system_root: None,
            toolchain: &[],
            programs: &[],
            reach: &[],
        };
        self.runner.run(&spec).unwrap()
    }

    fn run(&self, command: &str) -> CommandOutcome {
        self.run_in(&self.checkout("rev_1"), command, Duration::from_secs(30))
    }

    /// Nothing of any command is left: no container, bundle or `/tmp`.
    pub(super) fn left(&self) -> Vec<String> {
        let containers = self.runner.oci.list().unwrap().into_keys();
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

/// Every revision is built at one path, as Vercel builds at one (decision 0156), so a cache that records paths finds
/// on the next build what this one wrote: its folder, its programs and a variable naming a path in its checkout.
#[test]
fn builds_every_revision_at_one_path_where_its_programs_and_variables_find_it() {
    let fixture = fixture();
    for revision in ["rev_1", "rev_2"] {
        let checkout = fixture.checkout(revision);
        let bin = checkout.join("app/node_modules/.bin");
        std::fs::create_dir_all(&bin).unwrap();
        std::fs::write(bin.join("tool"), "#!/bin/sh\necho tool\n").unwrap();
        std::fs::set_permissions(bin.join("tool"), std::fs::Permissions::from_mode(0o755)).unwrap();
        let (dir, programs) = (checkout.join("app"), [bin]);
        let env = [("CACHE_DIR".to_owned(), format!("{}/.cache", checkout.display()))];
        let spec = CommandSpec {
            command: "pwd; tool; command -v tool; echo \"$CACHE_DIR\"; ls /weft/build/app",
            dir: &dir,
            checkout: &checkout,
            env: &env,
            timeout: Duration::from_secs(30),
            output: None,
            wrapper: None,
            home: None,
            image_root: None,
            system_root: None,
            toolchain: &[],
            programs: &programs,
            reach: &[],
        };
        let outcome = fixture.runner.run(&spec).unwrap();
        let wanted =
            "/weft/build/app\ntool\n/weft/build/app/node_modules/.bin/tool\n/weft/build/.cache\nnode_modules";
        assert_eq!((outcome.succeeded, outcome.output_tail.as_str()), (true, wanted), "{revision}");
        let at_its_own =
            fixture.run_in(&checkout, &format!("ls {} 2>&1", checkout.display()), Duration::from_secs(30));
        assert!(at_its_own.output_tail.contains("No such file or directory"), "{}", at_its_own.output_tail);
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
    let state = &fixture.runner.oci.state;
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
            system_root: None,
            toolchain: &[],
            programs: &[],
            reach: &[],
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
        system_root: None,
        toolchain: &folders,
        programs: &[],
        reach: &[],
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
        system_root: None,
        toolchain: &[],
        programs: &[],
        reach: &[],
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
        system_root: None,
        toolchain: &[],
        programs: &[],
        reach: &[],
    };
    let (bundle, ..) = fixture.runner.prepare("build-left", &spec, NOBODY).unwrap();
    let pasta =
        crate::procs::Proc::read(&std::fs::read_to_string(bundle.join("pasta.pid")).unwrap()).unwrap();
    let oci = &fixture.runner.oci;
    let started = oci.command().args(["run", "--detach", "--bundle"]).arg(&bundle).arg("build-left").status();
    assert!(started.unwrap().success());
    assert_eq!(oci.list().unwrap().get("build-left").map(String::as_str), Some("running"));
    let again = BuildContainers::new(&fixture.runner.dir, &fixture.cgroups, Box::new(Sh)).unwrap();
    assert_eq!(again.oci.list().unwrap().len(), 0);
    assert_eq!(fixture.left(), Vec::<String>::new());
    assert!(!pasta.runs_as(&crate::network::PASTAS), "its network goes with it, never left running unowned");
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
