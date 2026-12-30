//! How buildah is wrapped so a heavy build leaves the agent room to call in (decision 0194): delegated cgroup
//! first, then systemd-run, else nice — with the chosen path logged and held by these tests.

use std::os::unix::fs::MetadataExt;
use std::path::{Path, PathBuf};
use std::process::{Child, Command};
use std::time::Duration;

use weft_testkit::TempDir;
use weft_testkit::time_that_ran::Limit;

use super::cgroup::{AGENT_SUBGROUP, AGENT_WEIGHT, BUILD_WEIGHT, CONTROLLERS, LIMITS, PERIOD_US, ROOT};
use super::{
    BuildCgroup, Caps, Mechanism, Wrapped, argv, command, command_under, starts, test_delegated_base, wrap,
};

fn sample() -> Caps {
    capped_at(300, 6 * 1024)
}

fn capped_at(cpu_quota_percent: u32, megabytes: u64) -> Caps {
    let memory_high_bytes = megabytes * 1024 * 1024;
    Caps { cpu_quota_percent, memory_high_bytes, memory_max_bytes: memory_high_bytes * 7 / 6, pids: 4096 }
}

fn uid() -> u32 {
    std::fs::metadata("/proc/self").unwrap().uid()
}

/// A cgroup tree as plain files: enough for what `delegated_base` and `BuildCgroup::create` read and write.
fn tree(controllers: &str) -> TempDir {
    let root = TempDir::new("buildah-capped");
    std::fs::write(root.path().join("cgroup.controllers"), "cpuset cpu io memory pids\n").unwrap();
    let dir = root.path().join(UNIT.trim_start_matches('/'));
    std::fs::create_dir_all(dir.join(AGENT_SUBGROUP)).unwrap();
    std::fs::write(dir.join("cgroup.controllers"), controllers).unwrap();
    std::fs::write(dir.join("cgroup.procs"), "").unwrap();
    root
}

/// The agent's unit, as systemd names it.
const UNIT: &str = "/system.slice/weft-agent.service";

/// A tree with the agent's unit handed to it, and what `/proc/self/cgroup` says in it.
fn agent() -> (TempDir, String) {
    (tree("cpu memory pids\n"), format!("0::{UNIT}/{AGENT_SUBGROUP}\n"))
}

fn read(path: &Path) -> String {
    std::fs::read_to_string(path).unwrap_or_default().trim().to_owned()
}

/// A shell that takes all the processor it is let, until this is dropped: a test that fails leaves none running.
struct Burner {
    child: Child,
    /// After the child, as it can only go once nothing runs in it.
    cgroup: Option<BuildCgroup>,
}

impl Burner {
    fn start(mut wrapped: Wrapped) -> Self {
        wrapped.command.args(["-c", "while true; do :; done"]);
        Self { child: wrapped.command.spawn().expect("spawn burner"), cgroup: wrapped.cgroup }
    }

    /// One for each processor, and two at least.
    fn on_every_processor(wrapped: impl Fn() -> Wrapped) -> Vec<Self> {
        let burners = std::thread::available_parallelism().map_or(2, |n| n.get().max(2));
        (0..burners).map(|_| Self::start(wrapped())).collect()
    }
}

impl Drop for Burner {
    fn drop(&mut self) {
        let _ = self.child.kill();
        let _ = self.child.wait();
    }
}

/// Waits until `seen` is as it should be, and says what it was last where that never comes.
fn comes(what: &str, seen: impl Fn() -> String, so: impl Fn(&str) -> bool) {
    let limit = Limit::of(Duration::from_secs(60));
    loop {
        let last = limit.is_over();
        let now = seen();
        if so(&now) {
            return;
        }
        assert!(!last, "{what}, and it never came: {now:?}");
        std::thread::sleep(Duration::from_millis(5));
    }
}

/// How nice the process `pid` is: the 19th word of its `stat`, whose second, its name in brackets, may hold spaces.
fn niceness(pid: u32) -> i32 {
    let stat = read(Path::new(&format!("/proc/{pid}/stat")));
    stat.rsplit_once(')').unwrap().1.split_whitespace().nth(16).unwrap().parse().unwrap()
}

#[test]
fn prefers_delegated_cgroup_over_systemd_run_and_nice() {
    let (root, own) = agent();
    let wrapped = command_under(root.path(), &own, uid(), Path::new("buildah"), &sample(), true);
    assert_eq!(wrapped.mechanism, Mechanism::DelegatedCgroup);
    let cgroup = wrapped.cgroup.as_ref().expect("delegated wrap keeps a build cgroup");
    let words = argv(Path::new("buildah"), &sample(), &wrapped.mechanism, Some(&cgroup.procs()));
    assert_eq!(words[0], "sh");
    assert!(words[2].contains("cgroup.procs"), "{words:?}");
    assert!(words[2].contains("nice -n 10"), "{words:?}");
    assert_eq!((words[3].as_str(), words[4].as_str()), ("--", "buildah"));
}

#[test]
fn delegated_cgroup_writes_every_limit_then_cleans_up() {
    let (root, own) = agent();
    let caps = sample();
    let mut wrapped = command_under(root.path(), &own, uid(), Path::new("/bin/true"), &caps, false);
    assert_eq!(wrapped.mechanism, Mechanism::DelegatedCgroup);
    let cgroup = wrapped.cgroup.take().expect("build cgroup");
    let dir = cgroup.dir().to_path_buf();
    let quota_us = u64::from(caps.cpu_quota_percent) * (PERIOD_US / 100);
    assert_eq!(read(&dir.join("cpu.max")), format!("{quota_us} {PERIOD_US}"));
    assert_eq!(read(&dir.join("cpu.weight")), BUILD_WEIGHT.to_string());
    assert_eq!(read(&dir.join("memory.high")), caps.memory_high_bytes.to_string());
    assert_eq!(read(&dir.join("memory.max")), caps.memory_max_bytes.to_string());
    assert_eq!(read(&dir.join("pids.max")), "4096", "a fork bomb stops at its own build");
    let unit = root.path().join(UNIT.trim_start_matches('/'));
    assert_eq!(read(&unit.join(AGENT_SUBGROUP).join("cpu.weight")), AGENT_WEIGHT.to_string());
    assert_eq!(read(&unit.join("cgroup.subtree_control")), "+cpu +memory +pids");

    let status = wrapped.command.status().expect("sh wrapper and true");
    assert!(status.success(), "{status}");
    drop(cgroup);
    assert!(!dir.exists(), "build cgroup removed after the child exited: {}", dir.display());
}

/// The class: a controller handed to builds with only a soft limit, or none, leaves a build able to take all of it.
#[test]
fn holds_a_build_to_a_hard_limit_of_every_controller_it_is_given() {
    for controller in CONTROLLERS {
        let max = format!("{controller}.max");
        assert!(LIMITS.iter().any(|(file, _)| *file == max), "no {max}");
    }
    let words = argv(Path::new("buildah"), &sample(), &Mechanism::SystemdRun, None);
    for setting in ["CPUQuota=", "MemoryMax=", "TasksMax="] {
        assert!(words.iter().any(|word| word.starts_with(setting)), "a scope without {setting}: {words:?}");
    }
}

/// runc makes a step's container beside the cgroup buildah is in: that has to be one inside the build's, or the step
/// runs beside the build, held to nothing and left behind when it is stopped.
#[test]
fn starts_buildah_one_cgroup_down_so_its_steps_are_held_too() {
    let (root, own) = agent();
    let wrapped = command_under(root.path(), &own, uid(), Path::new("buildah"), &sample(), false);
    let cgroup = wrapped.cgroup.as_ref().unwrap();
    let beside_buildah = cgroup.procs().parent().unwrap().parent().unwrap().to_path_buf();
    assert_eq!(beside_buildah, cgroup.dir(), "a container beside buildah is inside the build's limits");
    let words = argv(Path::new("buildah"), &sample(), &Mechanism::SystemdRun, None);
    assert!(words.iter().any(|word| word == "Delegate=yes") && words.iter().any(|w| w.contains("mkdir")));
}

#[test]
fn stops_all_of_a_build_in_one_write_when_told_to_and_once_it_ends() {
    let (root, own) = agent();
    let wrapped = command_under(root.path(), &own, uid(), Path::new("buildah"), &sample(), false);
    let cgroup = wrapped.cgroup.unwrap();
    let kill = cgroup.dir().join("cgroup.kill");
    std::fs::write(&kill, "").unwrap();
    // A name of its own for the file, which goes with the cgroup's.
    let seen = root.path().join("seen");
    std::fs::hard_link(&kill, &seen).unwrap();
    cgroup.kill();
    assert_eq!(read(&seen), "1");
    std::fs::write(&seen, "").unwrap();
    drop(cgroup);
    assert_eq!(read(&seen), "1", "nothing a step left in the background outlives its build");
}

#[test]
fn stops_what_builds_of_an_agent_that_is_gone_left_and_no_one_elses() {
    let (root, _) = agent();
    let unit = root.path().join(UNIT.trim_start_matches('/'));
    let left = ["build-41-1000", "build-41-2000", "buildah-buildah3136982900"];
    let kept = ["build-42-1000", "agent", "app-build-41-1", "build-x"];
    for name in left.iter().chain(&kept) {
        std::fs::create_dir_all(unit.join(name)).unwrap();
    }
    assert_eq!(super::cgroup::stop_leftovers(root.path(), UNIT, |pid| pid == 42), left.len());
    assert!(left.iter().all(|name| !unit.join(name).exists()));
    assert!(kept.iter().all(|name| unit.join(name).exists()));
}

#[test]
fn delegated_cgroup_places_the_child_in_cgroup_procs() {
    let (root, own) = agent();
    let caps = capped_at(70, 64);
    let burner = Burner::start(command_under(root.path(), &own, uid(), Path::new("sh"), &caps, false));
    let procs = burner.cgroup.as_ref().expect("build cgroup").procs();
    let pid = burner.child.id().to_string();
    comes(
        "the child's id in cgroup.procs",
        || read(&procs),
        |ids| ids.split_whitespace().any(|id| id == pid),
    );
}

#[test]
fn falls_back_to_systemd_run_when_not_in_a_delegated_agent_cgroup() {
    let root = TempDir::new("buildah-capped-no-agent");
    std::fs::write(root.path().join("cgroup.controllers"), "cpu memory pids\n").unwrap();
    let wrapped =
        command_under(root.path(), "0::/user.slice/foo\n", uid(), Path::new("buildah"), &sample(), true);
    assert_eq!(wrapped.mechanism, Mechanism::SystemdRun);
    assert!(wrapped.cgroup.is_none());
    let words = argv(Path::new("buildah"), &sample(), &wrapped.mechanism, None);
    assert_eq!(words[0], "systemd-run");
    assert!(words.iter().any(|w| w == "CPUQuota=300%"), "{words:?}");
}

#[test]
fn falls_back_to_nice_when_delegated_and_systemd_run_are_unavailable() {
    let root = TempDir::new("buildah-capped-nice");
    std::fs::write(root.path().join("cgroup.controllers"), "cpu memory pids\n").unwrap();
    let wrapped =
        command_under(root.path(), "0::/user.slice/foo\n", uid(), Path::new("buildah"), &sample(), false);
    match &wrapped.mechanism {
        Mechanism::NiceFallback { why } => {
            assert!(why.contains("delegated cgroup unavailable"), "{why}");
            assert!(why.contains("systemd-run unavailable"), "{why}");
        }
        other => panic!("expected nice-fallback, got {other:?}"),
    }
    assert_eq!(
        argv(Path::new("buildah"), &sample(), &wrapped.mechanism, None),
        ["nice", "-n", "10", "--", "buildah"]
    );
    let status =
        command_under(root.path(), "0::/user.slice/foo\n", uid(), Path::new("true"), &sample(), false)
            .command
            .status()
            .expect("nice and true");
    assert!(status.success(), "{status}");
}

#[test]
fn host_caps_preserve_headroom() {
    let caps = Caps::for_host();
    assert!(caps.cpu_quota_percent >= 70, "{caps:?}");
    assert!(caps.memory_high_bytes > 0, "{caps:?}");
    let cpus = std::thread::available_parallelism().map(|n| n.get() as u32).unwrap_or(1);
    let headroom = cpus.saturating_mul(100).saturating_sub(caps.cpu_quota_percent);
    assert!(headroom >= 25, "cpu headroom {headroom}% for {cpus} processors: {caps:?}");
}

/// Every way a build is wrapped ends in this, so it holds whichever one this machine gives.
#[test]
fn every_wrapped_burner_comes_to_run_ten_nicer_than_who_started_it() {
    let caps = capped_at(70, 256);
    let nicer = (niceness(std::process::id()) + 10).min(19).to_string();
    for burner in Burner::on_every_processor(|| command(Path::new("sh"), &caps)) {
        let what = format!("a burner's niceness is to be {nicer}");
        comes(&what, || niceness(burner.child.id()).to_string(), |nice| nice == nicer);
    }
}

#[test]
fn delegated_base_finds_the_agents_unit_cgroup() {
    let (root, own) = agent();
    assert_eq!(test_delegated_base(root.path(), &own, uid()).unwrap(), UNIT);
    let why = test_delegated_base(root.path(), "0::/system.slice/weft-agent.service\n", uid()).unwrap_err();
    assert!(why.contains("DelegateSubgroup=agent"), "{why}");
}

/// A cgroup made for one test, which goes with it.
struct Made(PathBuf);

impl Drop for Made {
    fn drop(&mut self) {
        // By `rmdir`, the inner one first: the files of a cgroup cannot be removed.
        let _ = std::fs::remove_dir(self.0.join(AGENT_SUBGROUP));
        let _ = std::fs::remove_dir(&self.0);
    }
}

/// A real cgroup v2 parent this process can write: enough to prove delegated isolation caps CPU without
/// systemd-run (the production `User=weft` case). Left out, loudly, where the host will not hand one.
fn real_delegated_parent() -> Option<(Made, String)> {
    let own = std::fs::read_to_string("/proc/self/cgroup").ok()?;
    let path = own.lines().find_map(|line| line.strip_prefix("0::"))?;
    let parent = path.rsplit_once('/')?.0;
    if parent.is_empty() {
        return None;
    }
    let root = Path::new(ROOT);
    let dir = root.join(parent.trim_start_matches('/'));
    if dir.metadata().ok()?.uid() != uid() {
        return None;
    }
    let base_name = format!("weft-buildah-capped-{}", std::process::id());
    let base = format!("{parent}/{base_name}");
    let made = Made(root.join(base.trim_start_matches('/')));
    let base_dir = &made.0;
    std::fs::create_dir_all(base_dir.join(AGENT_SUBGROUP)).ok()?;
    std::fs::write(base_dir.join("cgroup.subtree_control"), "+cpu +memory +pids").ok()?;
    let _ = std::fs::write(base_dir.join(AGENT_SUBGROUP).join("cpu.weight"), "100");
    Some((made, base))
}

#[test]
fn delegated_cgroup_caps_a_cpu_burner_without_systemd_run() {
    let Some((_made, base)) = real_delegated_parent() else {
        eprintln!(
            "buildah capped_tests: this user owns no cgroup v2 around its own; left out the real CPU-cap proof"
        );
        // GitHub's runners run the tests in a unit of root's, as a user that may add no cgroup there, so CI leaves this
        // out, and no other suite tries it: it runs only where whoever runs the tests owns the cgroup around their own.
        // ast-grep-ignore: test-passed-over-in-ci
        return;
    };
    let own = format!("0::{base}/{AGENT_SUBGROUP}\n");
    let caps = capped_at(20, 64);
    let burners = Burner::on_every_processor(|| {
        let wrapped = command_under(Path::new(ROOT), &own, uid(), Path::new("sh"), &caps, false);
        assert_eq!(wrapped.mechanism, Mechanism::DelegatedCgroup, "must not fall through to nice");
        wrapped
    });
    for burner in &burners {
        let dir = burner.cgroup.as_ref().unwrap().dir();
        assert_eq!(read(&dir.join("cpu.weight")), BUILD_WEIGHT.to_string());
        let throttled = |stat: &str| {
            let times = stat.lines().find_map(|line| line.strip_prefix("nr_throttled "));
            times.is_some_and(|times| times != "0")
        };
        comes("nr_throttled in a burner's cpu.stat is to rise", || read(&dir.join("cpu.stat")), throttled);
    }
}

/// What systemd said on Ubuntu 24.04 to a scope with a niceness, which every build had asked for.
#[test]
fn a_scope_systemd_refuses_leaves_the_build_to_nice_and_says_what_systemd_said() {
    let refused = "Unknown assignment: Nice=10";
    let mut look = Command::new("sh");
    look.args(["-c", &format!("echo '{refused}' >&2; exit 1")]);
    let root = TempDir::new("buildah-capped-refused");
    let own = "0::/user.slice/foo\n";
    let wrapped = wrap(root.path(), own, uid(), Path::new("buildah"), &sample(), || starts(&mut look));
    assert_eq!(wrapped.command.get_program(), "nice");
    let Mechanism::NiceFallback { why } = &wrapped.mechanism else { panic!("{:?}", wrapped.mechanism) };
    assert!(why.contains("systemd-run unavailable") && why.contains(refused), "{why}");
    assert_eq!(starts(&mut Command::new("true")), Ok(()));
}

/// What a program in a scope of a build's own settings sees: how nice it is, its cgroup, and the limits of the scope,
/// which is the cgroup around it.
const SEEN: &str = "nice; own=$(sed -n 's/^0:://p' /proc/self/cgroup); echo \"$own\"; \
    cd \"/sys/fs/cgroup${own%/*}\" && cat cpu.max memory.max pids.max";

/// A setting a scope does not take is refused by systemd alone, so systemd is asked: as root, or through `sudo -n`.
#[test]
fn systemd_starts_a_scope_with_a_builds_own_settings_and_holds_it_to_them() {
    if !Path::new("/run/systemd/system").is_dir() {
        assert!(std::env::var_os("CI").is_none(), "systemd runs CI's runners");
        eprintln!("buildah capped_tests: systemd does not run here; left out starting a scope (CI does)");
        return;
    }
    let sudo = ["sudo", "-n"].map(str::to_owned);
    let sudo = if uid() == 0 { &sudo[..0] } else { &sudo[..] };
    let may = uid() == 0
        || Command::new("sudo").args(["-n", "true"]).output().is_ok_and(|asked| asked.status.success());
    if !may {
        assert!(std::env::var_os("CI").is_none(), "CI's runners have sudo without a password");
        eprintln!(
            "buildah capped_tests: neither root nor sudo without a password; left out starting a scope"
        );
        return;
    }
    let caps = sample();
    let words = [sudo, &argv(Path::new("sh"), &caps, &Mechanism::SystemdRun, None)].concat();
    let ran = Command::new(&words[0]).args(&words[1..]).args(["-c", SEEN]).output().unwrap();
    let said = String::from_utf8_lossy(&ran.stderr);
    assert!(ran.status.success(), "no such scope from {words:?}: {said}");
    let seen = String::from_utf8_lossy(&ran.stdout);
    let seen: Vec<&str> = seen.lines().collect();
    let own_nice = Command::new("nice").output().unwrap().stdout;
    let own_nice: i32 = String::from_utf8_lossy(&own_nice).trim().parse().unwrap();
    assert_eq!(seen[0], (own_nice + 10).min(19).to_string(), "how nice it is: {seen:?}");
    assert!(seen[1].ends_with(".scope/buildah"), "one cgroup down in the scope: {seen:?}");
    let quota_us = u64::from(caps.cpu_quota_percent) * (PERIOD_US / 100);
    let limits =
        [format!("{quota_us} {PERIOD_US}"), caps.memory_max_bytes.to_string(), caps.pids.to_string()];
    assert_eq!(seen[2..], limits, "cpu.max, memory.max and pids.max");
}
