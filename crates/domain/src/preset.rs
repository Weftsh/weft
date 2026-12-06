//! What framework detection found, and how it fills in what a deploy's own configuration left out.
//!
//! The deploy's configuration (`vercel.json`, a Procfile) always wins: a preset only fills settings it
//! left unset, as Vercel's framework presets do. A preset either serves files (an output directory) or
//! runs an app (a web process), never both.

use crate::deploy_spec::{BuildSettings, ConfigKind, ConfigWarning, DeploySpec, Service, ServiceKind};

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

    /// Fills each build setting this spec left unset from `preset`. The files it serves or the app it runs
    /// come from the preset only when the spec chose neither: a Procfile's processes and an
    /// `outputDirectory` stay as written.
    pub fn fill_from(&mut self, preset: Preset) {
        let Preset { build, services, warnings } = preset;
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
        if !chose_how_to_serve {
            own.output_directory = build.output_directory;
            self.services.extend(services.into_iter().filter(|s| s.kind == ServiceKind::Web));
        }
        self.warnings.extend(warnings);
    }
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
    fn carries_what_the_repository_asks_of_its_runtime_whatever_config_won() {
        let ask = crate::toolchain::ToolchainAsk {
            node: Some(crate::toolchain::NodeAsk::parse("20", "engines.node").unwrap()),
            manager: None,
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
