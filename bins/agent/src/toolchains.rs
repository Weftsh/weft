//! The runtime each build and app runs on (decision 0090): provided by the server's toolchains as the build that made
//! it recorded, and those no build kept here ran on removed once nothing has used them for 30 days.

use std::fs::DirEntry;
use std::io::ErrorKind;
use std::path::{Path, PathBuf};
use std::time::Duration;

use weft_domain::{DeploySpec, Toolchain};
use weft_ports::{Provided, Toolchains};

use crate::Agent;
use crate::kept_file::read_if_there;

/// How long a toolchain no build kept here ran on stays once nothing uses it.
pub(crate) const UNUSED_FOR: Duration = Duration::from_secs(30 * 86_400);

/// The folders of the toolchain `spec`'s build ran on, provided again (fetched first where this server lacks it):
/// none for an app with its own image, a build that recorded none, or a server that provides none.
pub(crate) fn folders(
    toolchains: Option<&dyn Toolchains>,
    spec: Option<&DeploySpec>,
) -> Result<Vec<PathBuf>, String> {
    let ran = spec.filter(|spec| spec.image.is_none()).and_then(|spec| spec.build.toolchain);
    match (toolchains, ran) {
        (Some(toolchains), Some(ran)) => toolchains
            .provide(&ran.ask())
            .map(|provided| Provided::folders(&provided))
            .map_err(|error| format!("{ran}, which its build ran on, could not be had: {error}")),
        _ => Ok(Vec::new()),
    }
}

/// The toolchains the builds kept under `builds` ran on, as each one's saved spec says; or which file or folder of
/// theirs cannot be read, and why.
pub(crate) fn kept_builds(builds: &Path) -> std::io::Result<Vec<Toolchain>> {
    let mut ran_on = Vec::new();
    for project in entries(builds)? {
        for file in entries(&project.path())? {
            if !file.file_name().to_string_lossy().ends_with(".deploy.json") {
                continue;
            }
            let held = read_if_there(&file.path()).map_err(|error| of(&file.path(), &error))?;
            let spec = held.and_then(|json| serde_json::from_slice::<DeploySpec>(&json).ok());
            ran_on.extend(spec.and_then(|spec| spec.build.toolchain));
        }
    }
    Ok(ran_on)
}

/// What is in the folder `dir`: nothing where there is none.
fn entries(dir: &Path) -> std::io::Result<Vec<DirEntry>> {
    match std::fs::read_dir(dir).and_then(Iterator::collect) {
        Err(error) if matches!(error.kind(), ErrorKind::NotFound | ErrorKind::NotADirectory) => {
            Ok(Vec::new())
        }
        read => read.map_err(|error| of(dir, &error)),
    }
}

/// `error`, saying that it is about `path`.
fn of(path: &Path, error: &std::io::Error) -> std::io::Error {
    std::io::Error::new(error.kind(), format!("{}: {error}", path.display()))
}

impl Agent {
    /// Removes each toolchain no build kept here ran on that nothing has used for 30 days: none while what one of
    /// them ran on cannot be read.
    pub(crate) fn prune_toolchains(&self) {
        let Some(toolchains) = self.apps.toolchains() else {
            return;
        };
        let pruned = kept_builds(&self.config.data_dir.join("builds"))
            .map_err(|error| format!("cannot read which of them the builds here ran on: {error}"))
            .and_then(|keep| toolchains.prune(&keep, UNUSED_FOR).map_err(|error| error.to_string()));
        match pruned {
            Ok(removed) => {
                for name in removed {
                    tracing::info!(
                        toolchain = name,
                        "a toolchain removed: no build here runs on it, and nothing has used it for 30 days"
                    );
                }
            }
            Err(error) => tracing::warn!(%error, "toolchains not pruned"),
        }
    }
}

#[cfg(test)]
mod tests {
    use std::sync::Arc;

    use weft_adapter_fakes::{ManualClock, MemoryToolchains, ScriptedRunner};
    use weft_domain::{ConfigKind, ImageConfig, ManagerTool, ManagerVersion, Version};
    use weft_testkit::toolchains::Published;
    use weft_testkit::{TempDir, traced};

    use super::*;
    use crate::claimed::tests::agent_of;
    use crate::kept_file::tests::{there_and_unreadable, unreadable};

    fn ran_on(node: Version, pnpm: Option<Version>) -> DeploySpec {
        let mut spec = DeploySpec::empty(ConfigKind::Detected);
        let manager = pnpm.map(|version| ManagerVersion { tool: ManagerTool::Pnpm, version });
        spec.build.toolchain = Some(Toolchain { node, manager, bun: None, program: None });
        spec
    }

    #[test]
    fn runs_an_app_on_the_toolchain_its_build_ran_on_fetching_it_where_the_server_lacks_it() {
        let published = Published::usual();
        let toolchains = MemoryToolchains::new("/t".into(), published.node, published.managers);
        let spec = ran_on(Version::new(20, 18, 1), Some(Version::new(9, 14, 4)));
        let found = folders(Some(&toolchains), Some(&spec)).unwrap();
        assert_eq!(found, [PathBuf::from("/t/pnpm/9.14.4"), PathBuf::from("/t/node/20.18.1")]);
        assert_eq!(toolchains.kept(), ["Node 20.18.1", "pnpm 9.14.4"]);
        assert_eq!(folders(None, Some(&spec)), Ok(Vec::new()), "a server that provides none");
        let mut image = spec;
        image.image = Some(ImageConfig::default());
        assert_eq!(folders(Some(&toolchains), Some(&image)), Ok(Vec::new()), "an image brings its own");
        let gone = ran_on(Version::new(15, 0, 0), None);
        let why = folders(Some(&toolchains), Some(&gone)).unwrap_err();
        assert!(why.starts_with("Node 15.0.0 with npm, which its build ran on, could not be had: "), "{why}");
    }

    #[test]
    fn keeps_the_toolchains_of_every_build_the_server_keeps() {
        let data = TempDir::new("agent-toolchains-kept");
        let shop = data.path().join("builds/prj_shop");
        std::fs::create_dir_all(&shop).unwrap();
        let write = |name: &str, spec: &DeploySpec| {
            std::fs::write(shop.join(name), serde_json::to_vec(spec).unwrap()).unwrap();
        };
        write("rev_1.deploy.json", &ran_on(Version::new(20, 18, 1), None));
        write("rev_2.deploy.json", &DeploySpec::empty(ConfigKind::Detected));
        std::fs::write(shop.join("rev_3.deploy.json"), "not json").unwrap();
        let kept = kept_builds(&data.path().join("builds")).unwrap();
        assert_eq!(
            kept,
            [Toolchain { node: Version::new(20, 18, 1), manager: None, bun: None, program: None }]
        );
    }

    /// Another build's may be the one it ran on: it was removed, and the app fetched it again or did not start.
    #[test]
    fn removes_no_toolchain_while_a_builds_settings_cannot_be_read() {
        for cannot_be_read in [unreadable, there_and_unreadable] {
            let data = TempDir::new("agent-toolchains-unread");
            let shop = data.path().join("builds/prj_shop");
            std::fs::create_dir_all(&shop).unwrap();
            let kept = shop.join("rev_1.deploy.json");
            let (used, unused) = (Version::new(20, 18, 1), Version::new(22, 11, 0));
            let spec = serde_json::to_vec(&ran_on(used, None)).unwrap();
            let clock = Arc::new(ManualClock::at(0));
            let published = Published::usual();
            let toolchains = MemoryToolchains::new("/t".into(), published.node, published.managers)
                .with_clock(clock.clone());
            for node in [used, unused] {
                folders(Some(&toolchains), Some(&ran_on(node, None))).unwrap();
            }
            clock.advance(UNUSED_FOR);
            let agent = agent_of(&data, "http://127.0.0.1:1", ScriptedRunner::default(), Arc::default())
                .with_toolchains(toolchains);
            cannot_be_read(&kept);

            let ((), events) = traced(|| agent.prune_toolchains());

            let [event] = events.as_slice() else { panic!("one line: {events:?}") };
            let why = event.fields.get("error").cloned().unwrap_or_default();
            assert!(why.contains(&*kept.to_string_lossy()) && why.contains("os error"), "{event:?}");
            std::fs::remove_file(&kept).unwrap();
            std::fs::write(&kept, &spec).unwrap();
            let ((), events) = traced(|| agent.prune_toolchains());
            let removed: Vec<_> = events.iter().filter_map(|event| event.fields.get("toolchain")).collect();
            assert_eq!(removed, ["Node 22.11.0"], "the next look removes as before, and only then");
            let left = agent.apps.toolchains().unwrap().prune(&[], Duration::ZERO).unwrap();
            assert_eq!(left, ["Node 20.18.1"]);
        }
    }
}
