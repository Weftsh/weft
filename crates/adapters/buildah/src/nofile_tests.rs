//! That every `buildah build` is given a raised `nofile` ulimit (decision 0204): the argv carries it, and a
//! real Dockerfile `RUN` sees `ulimit -n` at that ceiling and can open more than 2,048 files at once.

use std::os::unix::fs::PermissionsExt;
use std::path::{Path, PathBuf};
use std::process::Command;
use std::time::Duration;

use weft_ports::{ImageBuild, ImageBuilder};
use weft_testkit::TempDir;

use super::{Buildah, nofile};

/// Alpine base for Dockerfile `RUN` proofs: buildah builds with `--pull=false`, so cold CI runners need it
/// in the store first (same pattern as `prune_tests`).
const ALPINE: &str = "public.ecr.aws/docker/library/alpine:3.20";

/// buildah through a wrapper that records every argv, against a store of its own.
struct Recording {
    dir: TempDir,
    buildah: Buildah,
    log: PathBuf,
}

impl Recording {
    fn new() -> Self {
        let dir = TempDir::new("buildah-nofile");
        let log = dir.path().join("argv.log");
        let wrapper = dir.path().join("buildah");
        let root = dir.path().join("store");
        let runroot = dir.path().join("run");
        std::fs::write(
            &wrapper,
            format!(
                "#!/bin/sh\nprintf '%s\\n' \"$*\" >>'{}'\nexec buildah --root '{}' --runroot '{}' \"$@\"\n",
                log.display(),
                root.display(),
                runroot.display()
            ),
        )
        .unwrap();
        std::fs::set_permissions(&wrapper, std::fs::Permissions::from_mode(0o755)).unwrap();
        Self { dir, buildah: Buildah::at(wrapper), log }
    }

    fn path(&self) -> &Path {
        self.dir.path()
    }
}

#[test]
fn every_build_passes_ulimit_nofile_clamped_to_the_host() {
    let n = nofile::for_host().expect(
        "host hard nofile must be known so buildah gets --ulimit (raise the agent limit, or set a finite hard RLIMIT_NOFILE)",
    );
    let recording = Recording::new();
    let context = recording.path().join("context");
    std::fs::create_dir_all(&context).unwrap();
    std::fs::write(context.join("Dockerfile"), "FROM scratch\nCOPY hi /hi\n").unwrap();
    std::fs::write(context.join("hi"), "hi\n").unwrap();
    let rootfs = recording.path().join("rootfs");
    recording
        .buildah
        .build(&ImageBuild {
            context: &context,
            dockerfile: "Dockerfile",
            tag: "localhost/weft-nofile-argv:latest",
            args: &[],
            rootfs: &rootfs,
            timeout: Duration::from_secs(120),
            output: None,
        })
        .unwrap();
    let said = std::fs::read_to_string(&recording.log).unwrap();
    let expected = format!("--ulimit {}", nofile::arg(n));
    assert!(said.lines().any(|line| line.contains(&expected)), "buildah was not given {expected}: {said}");
    assert_eq!(nofile::argv(), Some(["--ulimit".to_owned(), nofile::arg(n)]));
}

#[test]
fn a_dockerfile_run_sees_the_raised_limit_and_opens_thousands_of_files() {
    let n = nofile::for_host().expect(
        "host hard nofile must be known so Dockerfile RUN sees a raised ulimit -n (finite hard RLIMIT_NOFILE required)",
    );
    assert!(
        Buildah::default().available(),
        "these tests need buildah: `apt install buildah` (decision 0077)"
    );
    // Own store + pull first: adapter builds with `--pull=false`, so a cold runner has no alpine yet.
    let dir = TempDir::new("buildah-nofile-run");
    let wrapper = dir.path().join("buildah");
    let root = dir.path().join("store");
    let runroot = dir.path().join("run");
    std::fs::write(
        &wrapper,
        format!(
            "#!/bin/sh\nexec buildah --root '{}' --runroot '{}' \"$@\"\n",
            root.display(),
            runroot.display()
        ),
    )
    .unwrap();
    std::fs::set_permissions(&wrapper, std::fs::Permissions::from_mode(0o755)).unwrap();
    let pulled = Command::new(&wrapper).args(["pull", ALPINE]).output().unwrap();
    assert!(pulled.status.success(), "pull {ALPINE}: {}", String::from_utf8_lossy(&pulled.stderr));
    let buildah = Buildah::at(wrapper);
    let context = dir.path().join("context");
    std::fs::create_dir_all(&context).unwrap();
    // Alpine's busybox: prove the soft limit, then open well past the default 1,024 that caused EMFILE.
    // Placeholder avoids Rust format! eating shell `$((…))`. A unique stamp busts buildah's layer cache so a
    // poisoned earlier RUN cannot leave an empty export.
    let stamp = super::run::nanos();
    let run = "\
got=$(ulimit -n) && echo \"$got\" > /nofile.txt \
&& test \"$got\" -ge __NOFILE__ \
&& i=0 && while [ \"$i\" -lt 3000 ]; do eval \"exec $((i+20))<>/dev/null\" || exit 1; i=$((i+1)); done \
&& echo opened_3000 > /opened.txt && echo __STAMP__ > /stamp.txt"
        .replace("__NOFILE__", &n.to_string())
        .replace("__STAMP__", &stamp.to_string());
    std::fs::write(context.join("Dockerfile"), format!("FROM {ALPINE}\nRUN {run}\n")).unwrap();
    let rootfs = dir.path().join("rootfs");
    let log = dir.path().join("build.log");
    let tag = format!("localhost/weft-nofile-run:{stamp}");
    buildah
        .build(&ImageBuild {
            context: &context,
            dockerfile: "Dockerfile",
            tag: &tag,
            args: &[],
            rootfs: &rootfs,
            timeout: Duration::from_secs(180),
            output: Some(&log),
        })
        .unwrap_or_else(|e| {
            panic!("{e}\n{}", std::fs::read_to_string(&log).unwrap_or_default());
        });
    let got = std::fs::read_to_string(rootfs.join("nofile.txt")).unwrap_or_else(|e| {
        panic!(
            "{e}\nrootfs={:?}\n{}",
            std::fs::read_dir(&rootfs).ok(),
            std::fs::read_to_string(&log).unwrap_or_default()
        );
    });
    assert_eq!(got.trim().parse::<u64>().unwrap(), n, "ulimit -n inside RUN");
    assert_eq!(std::fs::read_to_string(rootfs.join("opened.txt")).unwrap().trim(), "opened_3000");
    assert_eq!(std::fs::read_to_string(rootfs.join("stamp.txt")).unwrap().trim(), stamp.to_string());
}

#[test]
fn ulimit_argv_matches_nofile_for_host() {
    match nofile::for_host() {
        Some(n) => assert_eq!(nofile::argv(), Some(["--ulimit".to_owned(), nofile::arg(n)])),
        None => assert_eq!(nofile::argv(), None),
    }
}

#[test]
fn raise_matches_what_an_upgraded_agent_with_soft_1024_needs() {
    // Pure: systemd's common pre-LimitNOFILE shape (soft 1024, hard hundreds of thousands).
    let next = nofile::desired(Some(1_024), Some(524_288), false).expect("soft rises on upgrade");
    assert_eq!(next.current, Some(nofile::OPEN_FILES));
    assert_eq!(next.maximum, Some(524_288));
    // Live: calling raise at every start is safe (idempotent).
    let n = nofile::raise().expect("raise");
    assert_eq!(nofile::raise().expect("again"), n);
    assert!(n >= 1_024, "{n}");
}
