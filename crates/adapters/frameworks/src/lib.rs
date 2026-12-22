//! Framework detection over `package.json` and the lockfile, the last step of the config precedence
//! (PRD, "Vercel config compatibility"): the package manager from Corepack's `packageManager` or the
//! lockfile, the framework from the dependencies (or the one the deploy's configuration names), and that
//! framework's preset, as Vercel's are: install with the package manager, build with the `build` script or
//! the framework's own command, then serve its output directory or start its server.
//!
//! Framework config files are read as text, never run.

mod backend;
mod framework;
mod gatsby;
mod manager;
mod package;
mod programs;
mod routes;
mod runtime;
mod statics;

use weft_domain::{
    BuildHook, BuildSettings, ConfigKind, ConfigWarning, Preset, ProgramAsk, Service, ServiceKind,
    Transformed,
};
use weft_ports::{ConfigError, FrameworkDetector, RepoFiles};

pub use crate::backend::{
    ANSWERING, ANSWERING_SCRIPT, BESIDE, BESIDE_SCRIPT, FUNCTIONS_PRELOAD, FUNCTIONS_PRELOAD_SCRIPT,
    SERVER_HOST, SERVER_HOST_SCRIPT, TYPESCRIPT_HOOKS, TYPESCRIPT_HOOKS_SCRIPT,
};
use crate::framework::{Framework, Serve};
pub use crate::gatsby::{
    GATSBY_HOOK, GATSBY_HOOK_SCRIPT, GATSBY_NODE_FILES, GATSBY_SSR, GATSBY_SSR_SCRIPT, GatsbyNode,
    gatsby_node,
};
use crate::manager::Manager;
use crate::package::Package;

#[derive(Debug, Clone, Copy, Default)]
pub struct PackageJson;

impl FrameworkDetector for PackageJson {
    fn detect(&self, files: &dyn RepoFiles, named: Option<&str>) -> Result<Option<Preset>, ConfigError> {
        let Some(bytes) = files.read(package::FILE) else {
            return Ok(programs::without_package(files, named));
        };
        let package = Package::parse(&bytes)?;
        let found = Manager::detect(package.manager.as_deref(), files);
        let manager = found.manager;
        let mut warnings = Vec::new();
        let detected = Framework::detect(&package, files);
        let framework = match named {
            None => detected,
            Some(id) => Framework::from_id(id).unwrap_or_else(|| {
                warnings.push(warning(
                    ConfigKind::Detected.file(),
                    "framework",
                    &format!(
                        "`{id}` is not a framework Weft has a preset for, so package.json decides: {}",
                        detected.id()
                    ),
                ));
                detected
            }),
        };
        let plan = framework.plan(&package, manager, files);
        warnings.extend(plan.problems.iter().map(|p| warning(p.file, p.key, p.message)));
        let build_command = if package.has_script("build") && !plan.build_always {
            Some(manager.run("build"))
        } else {
            plan.build
        };
        let (mut toolchain_ask, unread) = runtime::ask(&package, &found, files);
        toolchain_ask.program = plan.program.map(ProgramAsk::of);
        warnings.extend(unread);
        let (bun, unread) = runtime::bun(&package);
        warnings.extend(unread);
        let mut build = BuildSettings {
            toolchain_ask: Some(toolchain_ask),
            bun,
            install_command: programs::install(plan.system, files, Some(manager.install())),
            system: plan.system,
            build_command,
            dev_command: package.has_script("dev").then(|| manager.run("dev")),
            framework: Some(framework.id().to_owned()),
            off_vercel: plan.off_vercel,
            hook: (matches!(framework, Framework::Static(site) if site.id == "gatsby")
                && gatsby::hooked(&package))
            .then_some(BuildHook::Gatsby),
            ..BuildSettings::default()
        };
        let mut services = Vec::new();
        match plan.serve {
            Serve::Files(dir) => {
                build.output_directory = Some(dir);
                build.output_within = plan.within;
                build.default_routes = plan.routes.map(routes::Routes::to_domain);
            }
            Serve::App(command) => {
                services.push(Service { name: "web".to_owned(), command, kind: ServiceKind::Web });
            }
            Serve::Server(entry) => {
                let command = backend::command(&entry);
                services.push(Service { name: "web".to_owned(), command, kind: ServiceKind::Web });
                // Vercel's backends name `public` whatever the checkout holds (`getOutputDirName`), so a `public` the
                // build writes is served too; with none, every request reaches the app.
                build.output_directory = Some("public".to_owned());
            }
            Serve::Worker(entry) => {
                let command = backend::worker_command(&entry);
                services.push(Service { name: "web".to_owned(), command, kind: ServiceKind::Web });
                build.output_directory = Some("dist/client".to_owned());
            }
            Serve::Checkout => {}
        }
        Ok(Some(Preset { build, services, warnings }))
    }

    fn hooked_routes(
        &self,
        files: &dyn RepoFiles,
        hook: BuildHook,
    ) -> Result<Option<Transformed>, ConfigError> {
        match hook {
            BuildHook::Gatsby => gatsby::routes(files),
        }
    }
}

fn warning(file: &str, key: &str, message: &str) -> ConfigWarning {
    ConfigWarning { file: file.to_owned(), key: key.to_owned(), message: message.to_owned() }
}

#[cfg(test)]
mod tests;

#[cfg(test)]
#[path = "statics_tests.rs"]
mod statics_tests;

#[cfg(test)]
#[path = "routes_tests.rs"]
mod routes_tests;

#[cfg(test)]
#[path = "programs_tests.rs"]
mod programs_tests;

#[cfg(test)]
#[path = "ruby_tests.rs"]
mod ruby_tests;
