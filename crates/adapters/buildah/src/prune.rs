//! Pruning buildah's store: every build of a project moves the project's tag to the image it made, and the image
//! the tag named before stays in the store with no name, with its layers, until something removes it. So does the
//! working container of a build that was stopped (timed out, or the agent killed). Left alone, those fill the
//! server's disk one build at a time.
//!
//! `buildah rmi --prune` removes only the images with no name that no named image is built on and no container
//! uses: the earlier builds of each project go, and the layers its next build reuses (the intermediate ones it
//! shares with its named image, and its base images, which are named) stay. `buildah prune --all` would remove the
//! base images too, and builds never pull (`--pull=false`), so they would fail from then on.
//!
//! Nothing is pruned while a build is under way in this process, or in another process of the same user, and prunes are serialized with each other and with
//! the start and end of each build, so nothing a build uses is taken from it.

use std::fs::File;
use std::path::PathBuf;
use std::process::{Command, Stdio};
use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::{Arc, Mutex, PoisonError};
use std::time::{Duration, Instant};

use super::Buildah;

/// How long one prune command may take before it is stopped.
const LIMIT: Duration = Duration::from_secs(300);

/// How many builds through any builder in this process are under way: every builder prunes the same store, and a
/// build through one must keep its working containers while another prunes.
static UNDER_WAY: AtomicUsize = AtomicUsize::new(0);

/// Held by pruning and by the start and end of a build, across every builder in this process.
static GATE: Mutex<()> = Mutex::new(());

/// The program buildah is run as, for pruning.
#[derive(Debug, Default)]
pub(crate) struct Builds {
    program: PathBuf,
}

/// Marks a build under way until it is dropped, which then prunes what the build left unused. Holds its shared lock
/// on the lock file every buildah build and prune of this user shares, so a prune in another process (another test,
/// say, on the same store) knows a build is under way here.
pub(crate) struct UnderWay {
    builds: Arc<Builds>,
    _shared: Option<File>,
}

/// The lock file, one per user, in the temporary folder.
fn lock_file() -> Option<File> {
    let user = std::env::var("USER").unwrap_or_else(|_| "user".to_owned());
    let user: String = user.chars().filter(char::is_ascii_alphanumeric).collect();
    std::fs::OpenOptions::new()
        .create(true)
        .truncate(false)
        .write(true)
        .open(std::env::temp_dir().join(format!("weft-buildah-{user}.lock")))
        .ok()
}

/// A shared lock, waited for: none where the lock file cannot be had, and builds and prunes go on without it.
fn shared() -> Option<File> {
    let file = lock_file()?;
    rustix::fs::flock(&file, rustix::fs::FlockOperation::LockShared).ok()?;
    Some(file)
}

/// An exclusive lock, not waited for; none while any build in another process holds its shared lock.
fn exclusive() -> Option<Option<File>> {
    let Some(file) = lock_file() else { return Some(None) };
    match rustix::fs::flock(&file, rustix::fs::FlockOperation::NonBlockingLockExclusive) {
        Ok(()) => Some(Some(file)),
        Err(_) => None,
    }
}

impl Builds {
    pub(crate) fn new(program: PathBuf) -> Arc<Self> {
        Arc::new(Self { program })
    }

    pub(crate) fn start(self: &Arc<Self>) -> UnderWay {
        let _gate = GATE.lock().unwrap_or_else(PoisonError::into_inner);
        UNDER_WAY.fetch_add(1, Ordering::SeqCst);
        let shared = shared();
        UnderWay { builds: Arc::clone(self), _shared: shared }
    }

    fn idle(&self) -> bool {
        UNDER_WAY.load(Ordering::SeqCst) == 0
    }
}

impl Drop for UnderWay {
    fn drop(&mut self) {
        let builds = &self.builds;
        let _gate = GATE.lock().unwrap_or_else(PoisonError::into_inner);
        UNDER_WAY.fetch_sub(1, Ordering::SeqCst);
        // After every build, whether it succeeded, failed or was stopped: what it left unused goes now.
        prune(builds);
    }
}

impl Buildah {
    pub(crate) fn with_builds(program: PathBuf) -> Arc<Builds> {
        Builds::new(program)
    }

    /// Prunes the store now: after a build, periodically, or when the disk is under its floor.
    pub(crate) fn prune_store(&self) {
        let _gate = GATE.lock().unwrap_or_else(PoisonError::into_inner);
        prune(&self.builds);
    }
}

/// Removes the working containers no build is using, when none is under way, then the images with no name that
/// nothing uses. Called with the gate held. A failure is said and otherwise ignored: pruning never fails a build.
fn prune(builds: &Builds) {
    // Never while a build is under way: between two of its steps, a layer it has made and not yet built on can be
    // named by nothing and used by no container, and buildah would prune it ("image not known" at its next step).
    // What is left is pruned once the last build under way ends, or at the next prune after.
    if !builds.idle() {
        return;
    }
    // Nor while a build in another process of this user is under way, on the same store.
    let Some(_exclusive) = exclusive() else { return };
    if builds.idle()
        && let Some(left) = containers(builds)
        && !left.is_empty()
    {
        let mut rm = command(builds);
        rm.arg("rm").args(&left);
        match run(rm) {
            Ok((true, _)) => {
                eprintln!("buildah: removed {} working container(s) a stopped build left", left.len());
            }
            Ok((false, why)) | Err(why) => eprintln!("buildah: working containers not removed: {why}"),
        }
    }
    let mut rmi = command(builds);
    rmi.args(["rmi", "--prune"]);
    match run(rmi) {
        Ok((true, said)) => {
            let removed = said.lines().filter(|line| line.trim().len() == 64).count();
            if removed > 0 {
                eprintln!("buildah: pruned {removed} image(s) earlier builds left unused");
            }
        }
        // An image a build under way uses is kept, and buildah says so: the next prune takes it.
        Ok((false, why)) if why.contains("in use") => {}
        Ok((false, why)) | Err(why) => eprintln!("buildah: unused images not pruned: {why}"),
    }
}

/// The working containers in the store; none where they cannot be listed.
fn containers(builds: &Builds) -> Option<Vec<String>> {
    let mut list = command(builds);
    list.args(["containers", "--quiet", "--noheading"]);
    let (ok, said) = run(list).ok()?;
    ok.then(|| said.lines().map(str::trim).filter(|id| !id.is_empty()).map(str::to_owned).collect())
}

fn command(builds: &Builds) -> Command {
    Buildah::command_for(&builds.program)
}

/// Runs `command` within `LIMIT`, answering whether it succeeded and what it printed (both streams). Its output
/// goes to a file of its own, so a prune that removes a great many images never fills a pipe and waits on it.
fn run(mut command: Command) -> Result<(bool, String), String> {
    let scratch = std::env::temp_dir().join(format!(
        "weft-buildah-prune-{}-{}",
        std::process::id(),
        super::run::nanos()
    ));
    let outcome = run_into(&mut command, &scratch);
    let _ = std::fs::remove_file(&scratch);
    outcome
}

fn run_into(command: &mut Command, scratch: &std::path::Path) -> Result<(bool, String), String> {
    let log = std::fs::File::create(scratch).map_err(|e| e.to_string())?;
    let errors = log.try_clone().map_err(|e| e.to_string())?;
    command.stdin(Stdio::null()).stdout(log).stderr(errors);
    let mut child = command.spawn().map_err(|e| e.to_string())?;
    let started = Instant::now();
    let status = loop {
        match child.try_wait() {
            Ok(Some(status)) => break status,
            Ok(None) if started.elapsed() >= LIMIT => {
                let _ = child.kill();
                let _ = child.wait();
                return Err(format!("took longer than {} seconds", LIMIT.as_secs()));
            }
            Ok(None) => std::thread::sleep(Duration::from_millis(50)),
            Err(e) => return Err(e.to_string()),
        }
    };
    let said = std::fs::read_to_string(scratch).unwrap_or_default();
    Ok((status.success(), said.trim().to_owned()))
}
