//! Snapshots of containers, by runc and CRIU (decision 0052): `runc checkpoint` stops a container with its whole
//! state (memory, open files, the socket it listens on) in an image folder, and `runc restore` runs it again from
//! there, in the bundle it was made from. Each container's config names a file in its bundle that CRIU reads its
//! options from (`org.criu.config`), written before each step: established connections are saved and, restored,
//! closed (the router opens new ones), and a restore uses CRIU's first mount engine, which takes the mounts of a
//! container with no image of its own as they are.
//!
//! It works where the agent is root with the capabilities CRIU needs to read another user's process, and CRIU is
//! installed and finds what it needs in the kernel (`probe`). Anywhere else it says why not, and the agent stops a
//! frozen app instead.

use std::fs::File;
use std::os::unix::fs::PermissionsExt;
use std::path::Path;
use std::process::{Command, Stdio};
use std::time::Duration;

use weft_os::{output, output_within};
use weft_ports::ProcessSpec;

use crate::RuncRuntime;
use crate::cli;
use crate::config::fingerprint;
use crate::launch::{cut_short, made_within};
use crate::services;

/// Why an image app is never snapshotted (decision 0077): it runs in pasta's user namespace.
const NOT_AN_IMAGE: &str = "an app built from a Dockerfile is not snapshotted: runc snapshots no process in a user namespace it did not make";

/// The file in a container's bundle that CRIU reads its options from.
pub(crate) const OPTIONS: &str = "criu.conf";

/// What CRIU is told when it saves a container: its established connections too, or it refuses to.
const SAVING: &str = "tcp-established\n";
/// What it is told when it restores one: those connections closed, and the mounts taken as they are.
const RESTORING: &str = "tcp-close\nmntns-compat-mode\n";

/// Set for CRIU as it saves a container, to turn its pagemap cache off. CRIU from 4.2 lists an app's guard regions
/// (`MADV_GUARD_INSTALL`, which glibc from 2.42 puts on every thread's stack) after its last mapping, out of address
/// order, and the cache's walk over the mappings that follow a small one stops on an assertion when it meets them
/// (`pagemap-cache.c:143`): on arm64, where the stack is the last mapping, whenever the stack happens to start less than
/// 512 KB into its 2 MB, as one of an Ubuntu 26.04 VM's did. Off, CRIU reads each mapping's pages on its own. runc starts
/// CRIU with its own environment.
const NO_PAGEMAP_CACHE: (&str, &str) = ("CRIU_PMC_OFF", "1");

/// The capabilities CRIU needs to save another user's process, by their bit in `/proc/<pid>/status`
/// (`linux/capability.h`): the last is the one a sandbox's root most often lacks, and without it CRIU cannot
/// read the app's resource limits.
const NEEDED: [(u32, &str); 4] =
    [(12, "CAP_NET_ADMIN"), (19, "CAP_SYS_PTRACE"), (21, "CAP_SYS_ADMIN"), (24, "CAP_SYS_RESOURCE")];

/// Why gVisor's containers are not snapshotted (decision 0107): its kernel uses the network pasta makes for each as its
/// own (`--network=host`), and its checkpoint refuses a sandbox on a network it was handed.
pub(crate) const UNDER_GVISOR: &str =
    "gVisor cannot checkpoint an app on a network it was handed, as each app's own network is";

/// Whether `engine`'s containers can be snapshotted here, and why not.
pub(crate) fn probe(root: bool, engine: &crate::Engine) -> Result<(), String> {
    if engine.gvisor() {
        return Err(UNDER_GVISOR.to_owned());
    }
    if !root {
        return Err("runc runs here as a user other than root, and CRIU needs root".to_owned());
    }
    let status = std::fs::read_to_string("/proc/self/status")
        .map_err(|e| format!("cannot read runc's capabilities: {e}"))?;
    let missing = missing_capabilities(&status)?;
    if !missing.is_empty() {
        return Err(format!("runc runs here without {}, which CRIU needs", missing.join(" and ")));
    }
    let checked = output_within(Command::new("criu").arg("check"), cli::QUICK);
    match checked {
        Err(_) => Err("CRIU is not installed".to_owned()),
        Ok(output) if output.status.success() => Ok(()),
        Ok(output) => {
            let said = String::from_utf8_lossy(&output.stderr);
            let said = said.lines().rev().find(|line| !line.trim().is_empty()).unwrap_or("it failed");
            Err(format!("`criu check` says: {}", said.trim()))
        }
    }
}

/// Which of the capabilities CRIU needs a process's `status` says it does not have in effect.
pub(crate) fn missing_capabilities(status: &str) -> Result<Vec<&'static str>, String> {
    let effective = status
        .lines()
        .find_map(|line| line.strip_prefix("CapEff:"))
        .and_then(|hex| u64::from_str_radix(hex.trim(), 16).ok())
        .ok_or("cannot read runc's capabilities")?;
    Ok(NEEDED.iter().filter(|(bit, _)| effective & (1 << bit) == 0).map(|(_, name)| *name).collect())
}

impl RuncRuntime {
    /// Saves a running container in `image` and stops it. Its bundle and record stay, for `bring_back`.
    pub(crate) fn save(&self, id: &str, image: &Path) -> Result<(), String> {
        if self.bundle(id).join(crate::image::IMAGE).exists() {
            return Err(NOT_AN_IMAGE.to_owned());
        }
        if services::is_one(&self.bundle(id)) {
            return Err(services::NOT_SNAPSHOTTED.to_owned());
        }
        self.snapshots.clone()?;
        if !self.known().contains(id) || self.status(id).as_deref() != Some("running") {
            return Err("it is not running".to_owned());
        }
        std::fs::create_dir_all(image)
            .and_then(|()| std::fs::set_permissions(image, std::fs::Permissions::from_mode(0o700)))
            .and_then(|()| std::fs::write(self.bundle(id).join(OPTIONS), SAVING))
            .map_err(|e| format!("cannot prepare its snapshot: {e}"))?;
        let mut checkpoint = self.runc();
        checkpoint
            .args(["checkpoint", "--image-path"])
            .arg(image)
            .arg(id)
            .env(NO_PAGEMAP_CACHE.0, NO_PAGEMAP_CACHE.1);
        saved_within(&mut checkpoint, image, cli::MAKING)?;
        self.known().remove(id);
        // Saved without its network (runc leaves out a namespace it was given by path), which `bring_back` makes anew:
        // its port on the server is free while it is frozen.
        crate::network::disconnect(&self.bundle(id));
        Ok(())
    }

    /// Runs again, from `image`, the container `save` stopped, held to `spec`'s limits as they are now, in a network
    /// made for it anew.
    pub(crate) fn bring_back(&self, spec: &ProcessSpec, image: &Path) -> Result<(), String> {
        if spec.image.is_some() {
            return Err(NOT_AN_IMAGE.to_owned());
        }
        if spec.service.is_some() {
            return Err(services::NOT_SNAPSHOTTED.to_owned());
        }
        self.snapshots.clone()?;
        let id = &spec.id;
        if !image.join("inventory.img").is_file() {
            return Err(format!("there is no snapshot in {}", image.display()));
        }
        let same = std::fs::read_to_string(self.record(id)).is_ok_and(|was| was == fingerprint(spec));
        if !same {
            return Err("its snapshot is of it as it was started another way".to_owned());
        }
        if self.status(id).is_some() {
            return Err("it is running already".to_owned());
        }
        let bundle = self.bundle(id);
        let joined =
            crate::isolation::for_app(self, spec).inspect_err(|_| crate::network::disconnect(&bundle))?;
        let restored = self.restore_into(spec, image, &joined);
        if restored.is_err() {
            crate::network::disconnect(&bundle);
        }
        restored?;
        self.known().insert(id.clone());
        crate::held_to::remember(self, id, spec.limits)
            .map_err(|e| format!("restored, but its limits were not kept: {e}"))
    }

    /// Has runc restore the container from `image`, its config joining the network `joined`.
    fn restore_into(
        &self,
        spec: &ProcessSpec,
        image: &Path,
        joined: &crate::isolation::Joined,
    ) -> Result<(), String> {
        let id = &spec.id;
        let log = self
            .write_config(spec, Some(joined))
            .and_then(|()| std::fs::write(self.bundle(id).join(OPTIONS), RESTORING))
            .and_then(|()| File::options().append(true).open(self.log(id)))
            .map_err(|e| format!("cannot prepare its restore: {e}"))?;
        let errors = log.try_clone().map_err(|e| e.to_string())?;
        // As `make` runs runc: what it makes for mount points must be ones the app's user can pass through. And in a
        // mount namespace of its own, private: before CRIU restores the container, runc mounts each of its bind mounts
        // under its root in the namespace runc runs in, recursively, and takes them away again; where the server's
        // mounts are shared, as systemd makes them, taking away its copy of the server's `/sys` takes the server's
        // own `/sys/fs/cgroup` with it.
        let mut restore = Command::new("sh");
        restore
            .args(["-c", "umask 022 && exec unshare --mount --propagation private -- \"$0\" \"$@\""])
            .args(self.oci.words())
            .args(["restore", "--detach", "--image-path"])
            .arg(image)
            .arg("--bundle")
            .arg(self.bundle(id))
            .arg(id)
            .stdin(Stdio::null())
            .stdout(log)
            .stderr(errors);
        let said = || why(&[], &image.join("restore.log"));
        let ran = made_within(&mut restore, "runc", cli::MAKING, said)?;
        if !ran.success() {
            drop(self.call(["delete", "--force", id]));
            return Err(said());
        }
        Ok(())
    }
}

/// Has `checkpoint`, which is runc, save a container in `image`, and says what CRIU logged there where it fails or is
/// stopped at `limit`.
fn saved_within(checkpoint: &mut Command, image: &Path, limit: Duration) -> Result<(), String> {
    let log = image.join("dump.log");
    let ran = output_within(checkpoint, limit).map_err(|e| cut_short("runc", &e, || why(&[], &log)))?;
    if ran.status.success() { Ok(()) } else { Err(why(&ran.stderr, &log)) }
}

/// What went wrong, from CRIU's own log (its errors), or runc's.
fn why(runc_said: &[u8], criu_log: &Path) -> String {
    let logged = std::fs::read_to_string(criu_log).unwrap_or_default();
    let errors: Vec<&str> = logged.lines().filter(|line| line.contains("Error")).take(3).collect();
    if !errors.is_empty() {
        return errors.join("\n");
    }
    let said = String::from_utf8_lossy(runc_said).trim().to_owned();
    if said.is_empty() { output::tail(criu_log) } else { said }
}

#[cfg(test)]
mod tests {
    use weft_testkit::told_when_stopped;

    use super::*;

    #[test]
    fn names_the_capabilities_criu_lacks() {
        let full = "Name:\tweft-agent\nCapEff:\t000001ffffffffff\nCapBnd:\t000001ffffffffff\n";
        assert_eq!(missing_capabilities(full), Ok(Vec::new()));
        // This cloud sandbox's root: everything but CAP_SYS_RESOURCE.
        let sandbox = "CapInh:\t0000000000000000\nCapEff:\t000001fffeffffff\n";
        assert_eq!(missing_capabilities(sandbox), Ok(vec!["CAP_SYS_RESOURCE"]));
        assert_eq!(missing_capabilities("CapEff:\t0000000000000000\n").map(|m| m.len()), Ok(4));
        assert!(missing_capabilities("Name:\tsomething\n").is_err());
    }

    #[test]
    fn says_why_from_criu_s_errors_first() {
        let dir = weft_testkit::TempDir::new("runc-snapshot-why");
        let log = dir.path().join("dump.log");
        std::fs::write(&log, "(00.01) Dumping\n(00.02) Error (criu/cr-dump.c:1): Can't get rlimit\n")
            .unwrap();
        assert_eq!(
            why(b"runc: checkpoint failed", &log),
            "(00.02) Error (criu/cr-dump.c:1): Can't get rlimit"
        );
        assert_eq!(
            why(b"runc: checkpoint failed", &dir.path().join("missing.log")),
            "runc: checkpoint failed"
        );
    }

    /// What is told of a snapshot that `script` makes in runc's place, given the path of CRIU's log.
    fn saved(script: &str, dir: &Path, limit: Duration) -> String {
        let mut checkpoint = Command::new("sh");
        checkpoint.args(["-c", script, "sh"]).arg(dir.join("dump.log"));
        saved_within(&mut checkpoint, dir, limit).unwrap_err()
    }

    const LOGS: &str = "echo '(00.02) Error (criu/seize.c:1): Busy' > \"$1\"";
    const LOGGED: &str = "(00.02) Error (criu/seize.c:1): Busy";

    #[test]
    fn a_snapshot_stopped_at_its_limit_is_told_with_criu_s_errors() {
        let dir = weft_testkit::TempDir::new("runc-save-stopped");
        let stopped = |script: &str, told: &dyn Fn(&str) -> String| {
            told_when_stopped(
                |limit| saved(script, dir.path(), limit),
                |limit| told(&format!("sh had not ended after {limit}, and was stopped")),
            );
        };
        stopped("sleep 60", &|only| format!("cannot run runc: {only}"));
        stopped(&format!("{LOGS}; sleep 60"), &|only| format!("cannot run runc: {only}\n{LOGGED}\n{only}"));
        stopped(&format!("{LOGS}; echo freezing >&2; sleep 60"), &|only| {
            format!("cannot run runc: {only}\nsh said:\nfreezing\n{LOGGED}\n{only}")
        });
    }

    /// However long a busy machine takes to run it: this one takes longer than the 500 ms a stopped one is given first.
    #[test]
    fn a_snapshot_that_fails_by_itself_is_told_by_criu_s_errors_alone() {
        let dir = weft_testkit::TempDir::new("runc-save-failed");
        assert_eq!(saved(&format!("{LOGS}; sleep 0.6; exit 1"), dir.path(), cli::QUICK), LOGGED);
    }

    #[test]
    fn a_restore_stopped_at_its_limit_is_told_with_criu_s_errors() {
        let dir = weft_testkit::TempDir::new("runc-restore-stopped");
        let log = dir.path().join("restore.log");
        let stopped = |script: &str, told: &dyn Fn(&str) -> String| {
            told_when_stopped(
                |limit| {
                    let mut restore = Command::new("sh");
                    restore.args(["-c", script, "sh"]).arg(&log).stdin(Stdio::null());
                    made_within(&mut restore, "runc", limit, || why(&[], &log)).unwrap_err()
                },
                |limit| told(&format!("sh had not ended after {limit}, and was stopped")),
            );
        };
        stopped("sleep 60", &|only| format!("cannot run runc: {only}"));
        let logs = "echo '(00.01) Restoring' > \"$1\"; echo '(00.02) Error (criu/mount.c:1): Busy' >> \"$1\"";
        stopped(&format!("{logs}; sleep 60"), &|only| {
            format!("cannot run runc: {only}\n(00.02) Error (criu/mount.c:1): Busy\n{only}")
        });
    }
}

#[cfg(test)]
#[path = "snapshot_tests.rs"]
mod with_criu;
