//! What a server's apps run in (decision 0047): containers where runc can make them (one is made and removed
//! as the agent starts, to be sure), each held to its limits when the agent is root, or plain processes of the
//! agent's user, or containers gVisor's runsc makes, each app on a kernel of its own (decision 0107)
//! (`WEFT_RUNTIME` chooses). Builds run where apps do (decision 0062): each command in a container of its own
//! beside them, made the same way, or as a plain process when apps are. The agent says which as it starts, and why
//! when it is not containers with limits; and whether a frozen app is snapshotted (decision 0052), and why not.
//!
//! A server moved from one to another has its apps started again, once, in the new one: what the others left
//! running is stopped, so no app runs twice.
//!
//! A server that already runs containers must never fall back to plain processes when pasta or weft-runtime is
//! mid-upgrade: that ran Dockerfile ENTRYPOINTs on the host in v0.1.8 (decision 0207).

use std::path::Path;
use std::time::{Duration, Instant};

use weft_adapter_buildah::Buildah;
use weft_adapter_process::{ProcessRuntime, ShellRunner};
use weft_adapter_runc::{BuildContainers, Engine, RuncRuntime};
use weft_ports::{CommandRunner, ImageBuilder, Runtime};

use crate::config::{Config, RuntimeChoice};

/// How long the agent waits for pasta / weft-runtime to finish an upgrade before giving up (decision 0207).
pub(crate) const PASTA_WAIT: Duration = Duration::from_secs(90);

/// Where every container's cgroup is made, under each hierarchy.
pub(crate) const CGROUPS: &str = "/weft";

type Runner = Box<dyn CommandRunner + Send + Sync>;

/// What apps run in, and what builds' commands run in.
pub(crate) fn chosen(config: &Config) -> std::io::Result<(Box<dyn Runtime + Send + Sync>, Runner, bool)> {
    let mut runtime = pick(config)?;
    runtime.chosen = crate::split_runtime::split(config, runtime.chosen)?;
    say_freezes(runtime.snapshots());
    let contained = runtime.contained();
    let runner = if contained { builds(config, &runtime.engine)? } else { plain(&runtime.why_plain) };
    Ok((runtime.chosen, runner, contained))
}

/// Says whether a frozen app is snapshotted, and why not (decision 0052).
pub(crate) fn say_freezes(snapshots: Result<(), String>) {
    match snapshots {
        Ok(()) => tracing::info!("frozen apps are snapshotted with CRIU, and woken where they were"),
        Err(why) => tracing::warn!(error = why, "frozen apps are stopped, and started afresh when woken"),
    }
}

/// The image previews' screenshots are taken with (decision 0084), where this server can take them: Chrome runs in a
/// container, from an image buildah builds. The agent says which as it starts.
pub(crate) fn screenshots(image: Option<String>, contained: bool, buildah: bool) -> Option<String> {
    let why = match image {
        None => "WEFT_SCREENSHOT_IMAGE is set empty",
        Some(_) if !contained => "Chrome runs in a container, and commands here run as plain processes",
        Some(_) if !buildah => "Chrome's image is built with buildah, which is not installed",
        Some(image) => {
            tracing::info!(image, "previews are smoke-tested with a screenshot, by Chrome");
            return Some(image);
        }
    };
    tracing::warn!(error = why, "previews are smoke-tested without a screenshot");
    None
}

/// The image Ruby's system comes from (decision 0158), where this server can build on it: builds run in containers,
/// on a system buildah builds from that image. The agent says which as it starts.
pub(crate) fn systems(image: Option<String>, contained: bool, buildah: bool) -> Option<String> {
    let why = match image {
        None => "WEFT_RUBY_IMAGE is set empty",
        Some(_) if !contained => "they build in a container, and commands here run as plain processes",
        Some(_) if !buildah => "their system is built with buildah, which is not installed",
        Some(image) => {
            tracing::info!(image, "Jekyll and Middleman sites build on Ruby's system");
            return Some(image);
        }
    };
    tracing::warn!(error = why, "Jekyll and Middleman sites cannot build here");
    None
}

/// Builds in containers beside the apps', made the same way, or as plain processes where runc cannot run one:
/// refused under `WEFT_RUNTIME=containers` or `gvisor`, which promise both.
fn builds(config: &Config, engine: &Engine) -> std::io::Result<Runner> {
    let dir = |engine: &Engine| {
        config.data_dir.join(if engine.gvisor() { "gvisor-builds" } else { "build-containers" })
    };
    let other = if engine.gvisor() { Engine::Runc } else { Engine::Gvisor { platform: None } };
    if dir(&other).exists() {
        drop(BuildContainers::with_engine(dir(&other), CGROUPS, Box::new(ShellRunner), other));
    }
    let made = BuildContainers::with_engine(dir(engine), CGROUPS, Box::new(ShellRunner), engine.clone())
        .and_then(|runner| match runner.check() {
            Ok(()) => Ok(runner),
            Err(why) => {
                Err(std::io::Error::other(format!("{} cannot run a build here: {why}", engine.program())))
            }
        });
    match made {
        Ok(runner) => {
            say_builds_run_in(engine, runner.limits());
            Ok(Box::new(runner))
        }
        Err(error) if config.runtime == RuntimeChoice::Either => Ok(plain(&error.to_string())),
        Err(error) => Err(std::io::Error::new(error.kind(), format!("{}: {error}", setting(config)))),
    }
}

/// The setting that promised containers, for an error that says it cannot keep the promise.
fn setting(config: &Config) -> &'static str {
    if config.runtime == RuntimeChoice::Gvisor { "WEFT_RUNTIME=gvisor" } else { "WEFT_RUNTIME=containers" }
}

/// What builds an app from its Dockerfile (decision 0077): buildah, where it is installed. The agent says which as
/// it starts, since a Dockerfile's build fails without it.
pub(crate) fn images(data: &Path) -> Option<Box<dyn ImageBuilder>> {
    let buildah = Buildah::new(data);
    if buildah.available() {
        tracing::info!("Dockerfiles are built with buildah");
        buildah.stop_leftovers();
        Some(Box::new(buildah))
    } else {
        tracing::warn!(
            "Dockerfiles cannot be built here: buildah is not installed (Weft's install puts it in)"
        );
        None
    }
}

/// Says that apps run in `engine`'s containers, held to `limits` or, where the agent is not root and was handed no
/// cgroup to hold them in (decision 0078), to none, and why.
fn say_apps_run_in(engine: &Engine, limits: Result<(), String>) {
    let engine = engine.describe();
    match limits {
        Ok(()) => tracing::info!(engine, "apps run in containers, each held to its limits"),
        Err(why) => tracing::warn!(
            engine,
            error = why,
            "apps run in containers, isolated but held to no limits: the agent is not root"
        ),
    }
}

/// As [`say_apps_run_in`], of builds' commands.
fn say_builds_run_in(engine: &Engine, limits: Result<(), String>) {
    let engine = engine.describe();
    match limits {
        Ok(()) => tracing::info!(engine, "builds run in containers, each command held to its limits"),
        Err(why) => tracing::warn!(
            engine,
            error = why,
            "builds run in containers, isolated but held to no limits: the agent is not root"
        ),
    }
}

fn plain(why: &str) -> Runner {
    tracing::warn!(error = why, "builds run as plain processes of the agent's user, isolated from nothing");
    Box::new(ShellRunner)
}

/// The runtime chosen, and why apps are not in containers when they are not.
struct Picked {
    chosen: Box<dyn Runtime + Send + Sync>,
    why_plain: String,
    /// What makes its containers, which makes builds' too.
    engine: Engine,
}

impl Picked {
    fn contained(&self) -> bool {
        self.why_plain.is_empty()
    }

    fn snapshots(&self) -> Result<(), String> {
        self.chosen.snapshots()
    }
}

fn pick(config: &Config) -> std::io::Result<Picked> {
    let processes = config.data_dir.join("run");
    let runc = config.data_dir.join("containers");
    let gvisor = config.data_dir.join("gvisor");
    let gvisor_engine = Engine::Gvisor { platform: config.gvisor_platform.clone() };
    if config.runtime == RuntimeChoice::Processes {
        tracing::info!("apps run as plain processes of the agent's user (WEFT_RUNTIME=processes)");
        retire_containers(&runc, Engine::Runc);
        retire_containers(&gvisor, gvisor_engine);
        let chosen = Box::new(ProcessRuntime::new(processes)?);
        return Ok(Picked { chosen, why_plain: "WEFT_RUNTIME=processes".to_owned(), engine: Engine::Runc });
    }
    let started = Instant::now();
    loop {
        let made = match config.runtime {
            RuntimeChoice::Gvisor => RuncRuntime::gvisor(&gvisor, CGROUPS, config.gvisor_platform.clone()),
            _ => RuncRuntime::new(&runc, CGROUPS),
        };
        let made = made.and_then(|runtime| match runtime.check() {
            Ok(()) => Ok(runtime),
            Err(why) => Err(std::io::Error::other(format!(
                "{} cannot make a container here: {why}",
                runtime.engine().program()
            ))),
        });
        match made {
            Ok(runtime) => {
                let engine = runtime.engine().clone();
                say_apps_run_in(&engine, runtime.limits());
                retire(&processes)?;
                match engine.gvisor() {
                    true => retire_containers(&runc, Engine::Runc),
                    false => retire_containers(&gvisor, gvisor_engine),
                }
                return Ok(Picked { chosen: Box::new(runtime), why_plain: String::new(), engine });
            }
            Err(error) if waiting_for_pasta(&error) && started.elapsed() < PASTA_WAIT => {
                tracing::warn!(
                    seconds_left = PASTA_WAIT.saturating_sub(started.elapsed()).as_secs(),
                    %error,
                    "waiting for pasta / weft-runtime before starting apps"
                );
                std::thread::sleep(Duration::from_millis(500));
            }
            Err(error) if config.runtime == RuntimeChoice::Either => {
                return either_plain_or_refuse(&processes, &runc, &gvisor, &error);
            }
            Err(error) => {
                return Err(std::io::Error::new(error.kind(), format!("{}: {error}", setting(config))));
            }
        }
    }
}

/// `WEFT_RUNTIME` unset: plain processes only on a server that has never held containers. One that already has
/// them must keep containers — falling back ran image ENTRYPOINTs on the host (decision 0207).
fn either_plain_or_refuse(
    processes: &Path,
    runc: &Path,
    gvisor: &Path,
    error: &std::io::Error,
) -> std::io::Result<Picked> {
    if held_containers(runc) || held_containers(gvisor) || held_containers(&runtime_home().join("containers"))
    {
        return Err(std::io::Error::other(format!(
            "refusing to fall back to plain processes: this server already has containers, and running a \
             Dockerfile image as `sh -c` on the host would fail (docker-entrypoint.sh: not found). Fix pasta / \
             weft-runtime first: {error} (decision 0207)"
        )));
    }
    tracing::warn!(%error, "apps run as plain processes of the agent's user, isolated from nothing");
    let chosen = Box::new(ProcessRuntime::new(processes)?);
    Ok(Picked { chosen, why_plain: error.to_string(), engine: Engine::Runc })
}

/// Whether `dir` holds containers an earlier agent or runtime left (fingerprints or bundles).
pub(crate) fn held_containers(dir: &Path) -> bool {
    if !dir.exists() {
        return false;
    }
    let fingerprints = std::fs::read_dir(dir).ok().into_iter().flatten().any(|entry| {
        entry.ok().is_some_and(|e| e.path().extension().is_some_and(|ext| ext == "fingerprint"))
    });
    if fingerprints {
        return true;
    }
    let bundles = dir.join("bundles");
    std::fs::read_dir(bundles).ok().is_some_and(|mut entries| entries.next().is_some())
}

fn runtime_home() -> std::path::PathBuf {
    std::env::var_os("WEFT_RUNTIME_HOME")
        .map(std::path::PathBuf::from)
        .unwrap_or_else(|| std::path::PathBuf::from("/var/lib/weft-runtime"))
}

/// Errors that mean pasta or weft-runtime is still mid-upgrade: wait and try again (decision 0207).
fn waiting_for_pasta(error: &std::io::Error) -> bool {
    let said = error.to_string();
    said.contains("SO_KEEPALIVE")
        || said.contains("decision 0202")
        || said.contains("pasta") && (said.contains("too old") || said.contains("not root"))
}

/// Stops the containers a runtime of another kind left in `dir`: taking them over and dropping the runtime stops
/// them.
fn retire_containers(dir: &Path, engine: Engine) {
    if dir.exists() {
        RuncRuntime::with_engine(dir, CGROUPS, engine).map(drop).ok();
    }
}

/// Stops the processes an agent running plain processes left in `dir`: taking them over and dropping the
/// runtime stops them.
fn retire(dir: &Path) -> std::io::Result<()> {
    if dir.exists() {
        drop(ProcessRuntime::new(dir)?);
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use weft_testkit::{TempDir, traced};

    #[test]
    fn says_gvisor_runs_the_containers_it_cannot_hold_to_limits() {
        let none = || Err("it was handed no cgroup".to_owned());
        let ((), events) = traced(|| {
            say_apps_run_in(&Engine::Gvisor { platform: None }, none());
            say_builds_run_in(&Engine::Runc, none());
        });
        let [apps, builds] = events.as_slice() else { panic!("a line each: {events:?}") };
        assert!(apps.message().starts_with("apps run in containers, isolated"), "{apps:?}");
        assert_eq!(apps.fields.get("engine").map(String::as_str), Some("gVisor (runsc)"));
        assert!(builds.message().starts_with("builds run in containers, isolated"), "{builds:?}");
        assert_eq!(builds.fields.get("engine").map(String::as_str), Some("runc"));
        for event in [apps, builds] {
            assert_eq!(event.level, "WARN");
            assert_eq!(event.fields.get("error").map(String::as_str), Some("it was handed no cgroup"));
        }
    }

    #[test]
    fn held_containers_sees_fingerprints_and_bundles() {
        let dir = TempDir::new("held-containers");
        assert!(!held_containers(dir.path()));
        std::fs::write(dir.path().join("prj.rev.web.fingerprint"), "x").unwrap();
        assert!(held_containers(dir.path()));
        let empty = TempDir::new("held-bundles");
        std::fs::create_dir_all(empty.path().join("bundles/prj.rev.web")).unwrap();
        assert!(held_containers(empty.path()));
    }

    #[test]
    fn waiting_for_pasta_matches_keepalive_and_upgrade_errors() {
        let keep = std::io::Error::other("pasta drops idle TCP connections that use SO_KEEPALIVE");
        assert!(waiting_for_pasta(&keep));
        let old = std::io::Error::other("decision 0202: this process is not root");
        assert!(waiting_for_pasta(&old));
        let other = std::io::Error::other("runc is not installed");
        assert!(!waiting_for_pasta(&other));
    }

    #[test]
    fn either_refuses_plain_fallback_when_containers_already_exist() {
        let dir = TempDir::new("either-refuse");
        let runc = dir.path().join("containers");
        std::fs::create_dir_all(&runc).unwrap();
        std::fs::write(runc.join("app.fingerprint"), "x").unwrap();
        let cause = std::io::Error::other("pasta still too old");
        let refused =
            either_plain_or_refuse(&dir.path().join("run"), &runc, &dir.path().join("gvisor"), &cause);
        let Err(err) = refused else {
            panic!("must refuse plain fallback when containers exist");
        };
        assert!(err.to_string().contains("refusing to fall back"), "{err}");
        assert!(err.to_string().contains("decision 0207"), "{err}");
    }
}
