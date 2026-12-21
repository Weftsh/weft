//! How buildah is wrapped so a heavy build leaves the agent room to call in (decision 0194).

use std::path::Path;
use std::process::Command;
use std::sync::atomic::{AtomicU64, Ordering};
use std::time::{Duration, Instant};

use super::{Caps, argv, command, use_systemd_run};

fn sample() -> Caps {
    Caps { cpu_quota_percent: 300, memory_high_bytes: 6 * 1024 * 1024 * 1024 }
}

#[test]
fn wraps_buildah_in_a_systemd_scope_when_systemd_run_works() {
    let words = argv(Path::new("buildah"), &sample());
    if use_systemd_run() {
        assert_eq!(words[0], "systemd-run");
        assert!(words.contains(&"--scope".to_owned()), "{words:?}");
        assert!(words.contains(&"--collect".to_owned()), "{words:?}");
        assert!(words.iter().any(|w| w == "CPUQuota=300%"), "{words:?}");
        assert!(words.iter().any(|w| w == "CPUWeight=20"), "{words:?}");
        assert!(words.iter().any(|w| w == "Nice=10"), "{words:?}");
        assert!(words.iter().any(|w| w == "IOWeight=20"), "{words:?}");
        assert!(words.iter().any(|w| w == "MemoryHigh=6442450944"), "{words:?}");
        assert!(words.windows(2).any(|w| w == ["--", "buildah"]), "{words:?}");
    } else {
        assert_eq!(words, ["nice", "-n", "10", "--", "buildah"]);
    }
}

#[test]
fn falls_back_to_nice_outside_systemd() {
    // This cloud sandbox (and unit tests on a laptop without a usable systemd) take the nice path; the branch
    // above holds the systemd-run argv when a probe succeeds.
    if use_systemd_run() {
        return;
    }
    let words = argv(Path::new("/usr/bin/buildah"), &sample());
    assert_eq!(words, ["nice", "-n", "10", "--", "/usr/bin/buildah"]);
    let mut cmd = command(Path::new("true"), &sample());
    cmd.arg("ignored-by-true-but-proves-args-append");
    // `nice -n 10 -- true …` still exits 0; the wrapper is what the OS runs.
    let status = cmd.status().expect("nice and true are on every Linux CI image");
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

/// A "heartbeat" on this thread keeps ticking while as many low-priority burners as processors run through the
/// same wrapper buildah uses: the agent must still get CPU under a heavy Dockerfile build.
#[test]
fn heartbeat_keeps_ticking_while_wrapped_cpu_burners_run() {
    let caps = Caps { cpu_quota_percent: 70, memory_high_bytes: 256 * 1024 * 1024 };
    let burners = std::thread::available_parallelism().map(|n| n.get()).unwrap_or(2).max(2);
    let mut children = Vec::with_capacity(burners);
    for _ in 0..burners {
        let mut cmd = command(Path::new("sh"), &caps);
        cmd.args(["-c", "while true; do :; done"]);
        children.push(cmd.spawn().expect("spawn burner"));
    }
    let ticks = AtomicU64::new(0);
    let started = Instant::now();
    while started.elapsed() < Duration::from_millis(400) {
        ticks.fetch_add(1, Ordering::Relaxed);
        std::thread::sleep(Duration::from_millis(1));
    }
    for mut child in children {
        let _ = child.kill();
        let _ = child.wait();
    }
    let count = ticks.load(Ordering::Relaxed);
    // ~400 one-millisecond sleeps; under mild scheduling noise still well above half.
    assert!(count >= 150, "only {count} heartbeat ticks in 400 ms beside {burners} wrapped burners");
}

#[test]
fn systemd_run_probe_matches_whether_a_scope_starts() {
    // Holds the OnceLock probe to a real attempt: when it says yes, a scope with our properties must start.
    if !use_systemd_run() {
        return;
    }
    let caps = sample();
    let words = argv(Path::new("/bin/true"), &caps);
    let status = Command::new(&words[0]).args(&words[1..]).status().expect("systemd-run");
    assert!(status.success(), "probe said systemd-run works, but {words:?} failed: {status}");
}
