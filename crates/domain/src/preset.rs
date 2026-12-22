//! What framework detection found, and how it fills in what a deploy's own configuration left out.
//!
//! The deploy's configuration (`vercel.json`, a Procfile) always wins: a preset only fills settings it
//! left unset, as Vercel's framework presets do. A preset either serves files (an output directory) or
//! runs an app (a web process), never both.

use crate::config_warning::ConfigWarning;
use crate::deploy_spec::{BuildSettings, ConfigKind, CronTask, DeploySpec, Service, ServiceKind};
use crate::toolchain::{ManagerAsk, called_manager};

/// Where a build keeps Weft's host for a server made for Vercel (decision 0133), which its web process starts with
/// the file that imports its framework: `node .weft/server-host.mjs src/index.ts`.
pub const SERVER_HOST: &str = ".weft/server-host.mjs";

/// Where a build keeps what loads its functions in `api/` into a framework's own server before it starts (Next.js,
/// Nuxt, Nitro, SvelteKit, Astro; decision 0137).
pub const FUNCTIONS_PRELOAD: &str = ".weft/preload.mjs";

/// The server Nitro builds for Node (Nitro's own apps and Nuxt's), started as `node .output/server/index.mjs`.
pub const NITRO_SERVER: &str = ".output/server/index.mjs";

/// The settings a framework's preset gives a repository.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Preset {
    /// The settings it fills in. `framework` is the preset's id, as `vercel.json`'s `framework` key names it
    /// (`nextjs`, `astro`).
    pub build: BuildSettings,
    /// The web process, for a framework that runs a server.
    pub services: Vec<Service>,
    /// What detection found that will not work here, and what to change.
    pub warnings: Vec<ConfigWarning>,
}

impl DeploySpec {
    /// A deploy configured by its framework's preset alone.
    pub fn from_preset(preset: Preset) -> Self {
        let mut spec = Self::empty(ConfigKind::Detected);
        spec.fill_from(preset);
        spec
    }

    /// Fills each build setting this spec left unset from `preset`, and whether its framework's build is told it is on
    /// Vercel (decision 0138), whatever serves the app. The files it serves or the app it runs
    /// come from the preset only when the spec chose neither: a Procfile's processes and an
    /// `outputDirectory` stay as written. The preset's `bun` is `engines.bun`'s, which decides with the config's
    /// `bunVersion` whether the app runs on Bun.
    pub fn fill_from(&mut self, preset: Preset) {
        let Preset { mut build, services, warnings } = preset;
        let default_routes = build.default_routes.take();
        let engines_bun = build.bun;
        let chose_how_to_serve = self.build.output_directory.is_some() || self.web().is_some();
        let own = &mut self.build;
        for (mine, theirs) in [
            (&mut own.install_command, build.install_command),
            (&mut own.build_command, build.build_command),
            (&mut own.dev_command, build.dev_command),
            (&mut own.framework, build.framework),
        ] {
            if mine.is_none() {
                *mine = theirs;
            }
        }
        if own.toolchain_ask.is_none() {
            own.toolchain_ask = build.toolchain_ask;
        }
        own.off_vercel |= build.off_vercel;
        own.hook = own.hook.or(build.hook);
        own.system = own.system.or(build.system);
        if !chose_how_to_serve {
            own.output_directory = build.output_directory;
            own.output_within = build.output_within;
            self.services.extend(services.into_iter().filter(|s| s.kind == ServiceKind::Web));
        }
        // Vercel routes by the preset whatever folder it serves, and Weft only where it serves files (decision 0146).
        if self.web().is_none() {
            self.build.default_routes = default_routes;
        }
        // A command that runs pnpm, Yarn or Bun in a repository that names no manager (a monorepo's app folder,
        // deployed on its own) gets it at its latest, as on Vercel's build image, which has every one (decision 0090).
        let called = commands(self).find_map(called_manager);
        if let (Some(ask), Some(tool)) = (self.build.toolchain_ask.as_mut(), called) {
            ask.manager.get_or_insert(ManagerAsk::latest(tool));
        }
        self.warnings.extend(warnings);
        // After the manager a command calls is found: Bun that only runs the app is fetched beside npm, not for it.
        self.run_on_bun(engines_bun);
    }
}

/// Every command the deploy runs: its install, build, dev and release commands, its processes and its crons.
fn commands(spec: &DeploySpec) -> impl Iterator<Item = &str> {
    let build = &spec.build;
    let own = [&build.install_command, &build.build_command, &build.dev_command, &build.release_command];
    let crons = spec.crons.iter().filter_map(|cron| match &cron.task {
        CronTask::Command(command) => Some(command.as_str()),
        CronTask::Path(_) => None,
    });
    own.into_iter()
        .flatten()
        .map(String::as_str)
        .chain(spec.services.iter().map(|s| s.command.as_str()))
        .chain(crons)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn settings(install: &str, build: &str, output: Option<&str>) -> BuildSettings {
        BuildSettings {
            install_command: Some(install.to_owned()),
            build_command: Some(build.to_owned()),
            output_directory: output.map(str::to_owned),
            framework: Some("astro".to_owned()),
            ..BuildSettings::default()
        }
    }

    fn web(command: &str) -> Service {
        Service { name: "web".to_owned(), command: command.to_owned(), kind: ServiceKind::Web }
    }

    #[test]
    fn configures_a_deploy_that_had_no_configuration() {
        let preset = Preset {
            build: settings("npm install", "npm run build", Some("dist")),
            services: Vec::new(),
            warnings: Vec::new(),
        };
        let spec = DeploySpec::from_preset(preset);
        assert_eq!(spec.source, ConfigKind::Detected);
        assert_eq!(spec.build.output_directory.as_deref(), Some("dist"));
        assert_eq!(spec.build.framework.as_deref(), Some("astro"));
    }

    #[test]
    fn never_overrides_what_the_configuration_set() {
        let mut spec = DeploySpec::empty(ConfigKind::Vercel);
        spec.build.build_command = Some("make site".to_owned());
        spec.build.output_directory = Some("public".to_owned());
        spec.fill_from(Preset {
            build: settings("pnpm install", "pnpm run build", None),
            services: vec![web("pnpm run start")],
            warnings: Vec::new(),
        });
        assert_eq!(spec.build.install_command.as_deref(), Some("pnpm install"));
        assert_eq!(spec.build.build_command.as_deref(), Some("make site"));
        assert_eq!(spec.build.output_directory.as_deref(), Some("public"));
        assert!(spec.services.is_empty(), "an output directory was chosen, so no app is added");
    }

    /// A Jekyll site whose `vercel.json` names its own build command still builds on Ruby's system (decision 0158).
    #[test]
    fn builds_on_the_system_its_preset_names_whatever_the_configuration_set() {
        let mut spec = DeploySpec::empty(ConfigKind::Vercel);
        spec.build.build_command = Some("bundle exec jekyll build --future".to_owned());
        let mut build = settings("bundle install", "jekyll build", Some("_site"));
        build.system = Some(crate::BuildSystem::Ruby);
        spec.fill_from(Preset { build, services: Vec::new(), warnings: Vec::new() });
        assert_eq!(spec.build.system, Some(crate::BuildSystem::Ruby));
        assert_eq!(spec.build.build_command.as_deref(), Some("bundle exec jekyll build --future"));
    }

    #[test]
    fn keeps_a_procfiles_processes_and_serves_no_preset_files() {
        let mut spec = DeploySpec::empty(ConfigKind::Procfile);
        spec.services.push(web("node server.js"));
        spec.fill_from(Preset {
            build: settings("npm install", "npm run build", Some("dist")),
            services: vec![web("npm run start")],
            warnings: Vec::new(),
        });
        assert_eq!(spec.build.build_command.as_deref(), Some("npm run build"));
        assert_eq!(spec.build.output_directory, None);
        assert_eq!(spec.services, [web("node server.js")]);
    }

    #[test]
    fn routes_by_the_preset_only_where_files_are_served() {
        let spa = crate::default_routes::DefaultRoutes {
            fallback: Some(crate::default_routes::Fallback {
                page: "/index.html".to_owned(),
                headers: Vec::new(),
            }),
            ..Default::default()
        };
        let mut build = settings("npm install", "npm run build", Some("build"));
        build.default_routes = Some(spa.clone());
        let mut chosen = DeploySpec::empty(ConfigKind::Vercel);
        chosen.build.output_directory = Some("out".to_owned());
        chosen.fill_from(Preset { build: build.clone(), services: Vec::new(), warnings: Vec::new() });
        assert_eq!(
            chosen.build.default_routes,
            Some(spa),
            "whatever folder the deploy file names, as on Vercel"
        );
        let mut procfile = DeploySpec::empty(ConfigKind::Procfile);
        procfile.services.push(web("node server.js"));
        procfile.fill_from(Preset { build, services: Vec::new(), warnings: Vec::new() });
        assert_eq!(procfile.build.default_routes, None, "an app answers every path");
    }

    #[test]
    fn keeps_a_build_its_framework_keeps_off_vercel_off_it_whatever_serves_the_app() {
        let mut build = settings("npm install", "nuxt build", None);
        build.off_vercel = true;
        let mut spec = DeploySpec::empty(ConfigKind::Procfile);
        spec.services.push(web("node .output/server/index.mjs"));
        spec.fill_from(Preset { build, services: Vec::new(), warnings: Vec::new() });
        assert!(spec.build.off_vercel, "even where the Procfile runs the app");
        let mut plain = DeploySpec::empty(ConfigKind::Vercel);
        plain.fill_from(Preset {
            build: settings("npm install", "vite build", None),
            services: Vec::new(),
            warnings: Vec::new(),
        });
        assert!(!plain.build.off_vercel);
    }

    #[test]
    fn runs_the_presets_app_when_the_configuration_chose_nothing() {
        let mut spec = DeploySpec::empty(ConfigKind::Vercel);
        spec.fill_from(Preset {
            build: settings("npm install", "npm run build", None),
            services: vec![web("npm run start")],
            warnings: vec![ConfigWarning {
                file: "package.json".to_owned(),
                key: "x".to_owned(),
                message: "y".to_owned(),
            }],
        });
        assert_eq!(spec.web().map(|s| s.command.as_str()), Some("npm run start"));
        assert_eq!(spec.warnings.len(), 1);
    }

    #[test]
    fn provides_the_package_manager_a_command_runs_where_the_repository_names_none() {
        use crate::toolchain::{ManagerTool, ToolchainAsk};
        let manager = |spec: DeploySpec| spec.build.toolchain_ask.and_then(|ask| ask.manager);
        let fill = |spec: &mut DeploySpec, ask: ToolchainAsk| {
            let mut build = settings("npm install", "npm run build", None);
            build.toolchain_ask = Some(ask);
            spec.fill_from(Preset { build, services: Vec::new(), warnings: Vec::new() });
        };
        let nothing = ToolchainAsk { node: None, manager: None, bun: None, program: None };

        let mut vercel = DeploySpec::empty(ConfigKind::Vercel);
        vercel.build.install_command = Some("cd ../.. && pnpm install".to_owned());
        fill(&mut vercel, nothing.clone());
        assert_eq!(manager(vercel), Some(ManagerAsk::latest(ManagerTool::Pnpm)));

        let mut procfile = DeploySpec::empty(ConfigKind::Procfile);
        procfile.services.push(web("bun server.js"));
        fill(&mut procfile, nothing.clone());
        assert_eq!(manager(procfile), Some(ManagerAsk::latest(ManagerTool::Bun)));

        let mut cron = DeploySpec::empty(ConfigKind::Platform);
        cron.crons.push(crate::deploy_spec::Cron::command("yarn run report", "0 * * * *"));
        fill(&mut cron, nothing.clone());
        assert_eq!(manager(cron), Some(ManagerAsk::latest(ManagerTool::Yarn)));

        // What the repository names wins, at its version.
        let named = ToolchainAsk {
            node: None,
            manager: ManagerAsk::from_package_manager("yarn@1.22.22"),
            bun: None,
            program: None,
        };
        let mut spec = DeploySpec::empty(ConfigKind::Vercel);
        spec.build.build_command = Some("pnpm run build".to_owned());
        fill(&mut spec, named.clone());
        assert_eq!(manager(spec), named.manager);

        // npm's own commands ask for nothing more.
        let mut spec = DeploySpec::empty(ConfigKind::Vercel);
        fill(&mut spec, nothing);
        assert_eq!(manager(spec), None);
    }

    #[test]
    fn carries_what_the_repository_asks_of_its_runtime_whatever_config_won() {
        let ask = crate::toolchain::ToolchainAsk {
            node: Some(crate::toolchain::NodeAsk::parse("20", "engines.node").unwrap()),
            manager: None,
            bun: None,
            program: None,
        };
        let mut spec = DeploySpec::empty(ConfigKind::Procfile);
        spec.services.push(web("node server.js"));
        let mut build = settings("npm install", "npm run build", None);
        build.toolchain_ask = Some(ask.clone());
        spec.fill_from(Preset { build, services: Vec::new(), warnings: Vec::new() });
        assert_eq!(spec.build.toolchain_ask, Some(ask));
        // Never kept: the build keeps what it chose instead.
        let json = serde_json::to_value(&spec).unwrap();
        assert!(json["build"].get("toolchain_ask").is_none(), "{json}");
    }
}
