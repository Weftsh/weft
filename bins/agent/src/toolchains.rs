//! The runtime each build and app runs on (decision 0090): provided by the server's toolchains as the build that made
//! it recorded, and those no build kept here ran on removed once nothing has used them for 30 days.

use std::path::{Path, PathBuf};
use std::time::Duration;

use weft_domain::{DeploySpec, Toolchain};
use weft_ports::{Provided, Toolchains};

use crate::Agent;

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

/// The toolchains the builds kept under `builds` ran on, as each one's saved spec says.
pub(crate) fn kept_builds(builds: &Path) -> Vec<Toolchain> {
    let entries = |dir: &Path| std::fs::read_dir(dir).into_iter().flatten().filter_map(Result::ok);
    let specs = entries(builds).flat_map(|project| entries(&project.path()).collect::<Vec<_>>());
    specs
        .filter(|file| file.file_name().to_string_lossy().ends_with(".deploy.json"))
        .filter_map(|file| std::fs::read(file.path()).ok())
        .filter_map(|json| serde_json::from_slice::<DeploySpec>(&json).ok())
        .filter_map(|spec| spec.build.toolchain)
        .collect()
}

impl Agent {
    /// Removes each toolchain no build kept here ran on that nothing has used for 30 days.
    pub(crate) fn prune_toolchains(&self) {
        let Some(toolchains) = self.apps.toolchains() else {
            return;
        };
        let keep = kept_builds(&self.config.data_dir.join("builds"));
        match toolchains.prune(&keep, UNUSED_FOR) {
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
    use weft_adapter_fakes::MemoryToolchains;
    use weft_domain::{ConfigKind, ImageConfig, ManagerTool, ManagerVersion, Version};
    use weft_testkit::TempDir;
    use weft_testkit::toolchains::Published;

    use super::*;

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
        let kept = kept_builds(&data.path().join("builds"));
        assert_eq!(
            kept,
            [Toolchain { node: Version::new(20, 18, 1), manager: None, bun: None, program: None }]
        );
    }
}
