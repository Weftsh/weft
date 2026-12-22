//! Which configuration a deploy follows (PRD, "Config precedence"): `platform.json` → `vercel.json` →
//! Procfile → Dockerfile → framework detection. After a build, `.vercel/output` comes first.
//!
//! The project's own build settings fill in what a config file leaves out (decision 0098), and framework detection
//! fills in the rest, as Vercel's framework presets do: a `vercel.json` with only rewrites still installs, builds
//! and serves its framework. A Dockerfile is filled in by nothing: it says how its app is built and run (decision
//! 0077). A project's `node_version` overrides `engines.node`, `.nvmrc` and `.node-version` on the toolchain ask
//! after detection (decision 0090).

use weft_domain::{ConfigKind, DeploySpec, ProjectBuild, RouteTable};
use weft_ports::{ConfigError, ConfigSource, FrameworkDetector, RepoFiles};

/// The configuration a deploy follows: the highest-precedence config file found, with whatever it leaves
/// unset filled in by the project's own build settings, then by its framework's preset (the one it names, or the
/// one detected). With no config file, the project's settings and the preset; `None` when there is none of these,
/// and the checkout is served as it is. A file too large to read is an error, never taken for one that is not there.
pub fn resolve_deploy(
    sources: &[&dyn ConfigSource],
    detector: &dyn FrameworkDetector,
    files: &dyn RepoFiles,
    project: &ProjectBuild,
) -> Result<Option<DeploySpec>, ConfigError> {
    let resolved = resolve((sources, detector), files, project);
    files.unread().map_or(resolved, Err)
}

fn resolve(
    (sources, detector): (&[&dyn ConfigSource], &dyn FrameworkDetector),
    files: &dyn RepoFiles,
    project: &ProjectBuild,
) -> Result<Option<DeploySpec>, ConfigError> {
    if let Some(path) = project.custom_dockerfile() {
        let mut spec = sources
            .iter()
            .find(|source| source.kind() == ConfigKind::Dockerfile)
            .map(|source| source.load_at(path, files))
            .transpose()?
            .flatten()
            .ok_or_else(|| ConfigError::Invalid {
                file: path.to_owned(),
                message: "not found in the repository".to_owned(),
            })?;
        if project.has_command_settings() {
            spec.warn(
                path,
                "(whole file)",
                "says how the app is built and run, so the project's build settings are not used",
            );
        }
        return Ok(Some(spec));
    }
    let active: Vec<&dyn ConfigSource>;
    let effective_sources = if project.dockerfile_disabled() {
        active = sources.iter().copied().filter(|s| s.kind() != ConfigKind::Dockerfile).collect();
        active.as_slice()
    } else {
        sources
    };
    let mut chosen = resolve_config(effective_sources, files)?;
    if let Some(spec) = chosen.as_mut().filter(|spec| spec.build.dockerfile.is_some()) {
        // The Dockerfile says how the app is built and run (decision 0077).
        if project.has_command_settings() {
            let file = spec.source.file();
            spec.warn(
                file,
                "(whole file)",
                "says how the app is built and run, so the project's build settings are not used",
            );
        }
        return Ok(chosen);
    }
    if project.has_command_settings() {
        chosen.get_or_insert_with(|| DeploySpec::empty(ConfigKind::Detected)).fill_from_project(project);
    }
    let named = chosen.as_ref().and_then(|spec| spec.build.framework.clone());
    let preset = detector.detect(files, named.as_deref())?;
    let mut resolved = match (chosen, preset) {
        (Some(mut spec), Some(preset)) => {
            spec.fill_from(preset);
            Some(spec)
        }
        (Some(spec), None) => Some(spec),
        (None, Some(preset)) => Some(DeploySpec::from_preset(preset)),
        (None, None) => None,
    };
    if let Some(spec) = resolved.as_mut() {
        apply_node_version(spec, project);
    }
    Ok(resolved)
}

/// Puts the project's `node_version` on the toolchain ask when the deploy already asks for a Node runtime:
/// project override wins over `engines.node`, `.nvmrc` and `.node-version`. A deploy that fetches no Node (no
/// `package.json`, a Dockerfile image, a Ruby site) is left alone.
fn apply_node_version(spec: &mut DeploySpec, project: &ProjectBuild) {
    let Some(override_ask) = project.node_ask() else { return };
    let Some(ask) = spec.build.toolchain_ask.as_mut() else { return };
    if let Some(previous) = ask.node.replace(override_ask) {
        let theirs = project.node_version.as_deref().unwrap_or_default();
        spec.warn(
            "project settings",
            "nodeVersion",
            &format!("set on the project as `{theirs}`, so {previous} is not used"),
        );
    }
}

/// The spec from the highest-precedence config file found, or `None` when there is none (framework
/// detection then decides). Every lower-precedence config that is also present is named in a warning, so
/// nothing is skipped silently. A route the router could not compile stops the deploy and says why, as Vercel's
/// does, rather than a build that goes ready and is never served.
pub fn resolve_config(
    sources: &[&dyn ConfigSource],
    files: &dyn RepoFiles,
) -> Result<Option<DeploySpec>, ConfigError> {
    let mut ordered: Vec<&dyn ConfigSource> = sources.to_vec();
    ordered.sort_by_key(|source| source.kind());
    let mut chosen: Option<DeploySpec> = None;
    for source in ordered {
        let Some(found) = source.load(files)? else { continue };
        match &mut chosen {
            None => chosen = Some(found),
            Some(spec) => {
                let message =
                    format!("present, but {} takes precedence, so it is not used", spec.source.file());
                spec.warn(found.source.file(), "(whole file)", &message);
            }
        }
    }
    if let Some(spec) = &chosen {
        RouteTable::compile(spec).map_err(|refused| ConfigError::Invalid {
            file: spec.source.file().to_owned(),
            message: refused.to_string(),
        })?;
    }
    Ok(chosen)
}

#[cfg(test)]
mod tests {
    use super::*;
    use weft_adapter_config_dockerfile::Dockerfile;
    use weft_adapter_config_procfile::Procfile;
    use weft_adapter_config_vercel::VercelJson;
    use weft_adapter_fakes::MemoryFiles;
    use weft_adapter_frameworks::PackageJson;

    const NONE: &ProjectBuild = &ProjectBuild {
        install_command: None,
        build_command: None,
        output_directory: None,
        dev_command: None,
        dockerfile_path: None,
        node_version: None,
    };

    const SOURCES: [&dyn ConfigSource; 2] = [&Procfile, &VercelJson];

    #[test]
    fn follows_vercel_json_over_a_procfile_and_says_so() {
        let files =
            MemoryFiles::new(&[("vercel.json", r#"{"buildCommand": "make"}"#), ("Procfile", "web: x")]);
        let spec = resolve_config(&SOURCES, &files).unwrap().unwrap();
        assert_eq!(spec.source, ConfigKind::Vercel);
        assert!(spec.services.is_empty());
        let warning = &spec.warnings[0];
        assert_eq!((warning.file.as_str(), warning.key.as_str()), ("Procfile", "(whole file)"));
        assert_eq!(warning.message, "present, but vercel.json takes precedence, so it is not used");
    }

    #[test]
    fn falls_back_to_the_procfile_alone() {
        let spec = resolve_config(&SOURCES, &MemoryFiles::new(&[("Procfile", "web: x")])).unwrap().unwrap();
        assert_eq!(spec.source, ConfigKind::Procfile);
        assert!(spec.warnings.is_empty());
    }

    #[test]
    fn leaves_a_repository_with_no_config_to_framework_detection() {
        assert_eq!(resolve_config(&SOURCES, &MemoryFiles::new(&[("index.html", "<h1>hi</h1>")])), Ok(None));
    }

    #[test]
    fn stops_on_a_broken_config_even_when_another_would_do() {
        let files = MemoryFiles::new(&[("vercel.json", "{"), ("Procfile", "web: x")]);
        assert!(
            matches!(resolve_config(&SOURCES, &files), Err(ConfigError::Invalid { file, .. }) if file == "vercel.json")
        );
    }

    #[test]
    fn stops_on_a_route_the_router_could_not_serve_and_says_why() {
        // It went ready, took production and answered 503, the reason only in the router's own log (9 December).
        for (source, why) in [
            ("/((?(5)a)*/x)", "it uses a conditional, which JavaScript's regular expressions do not have"),
            ("/{a}", "`{...}` groups are not supported"),
        ] {
            let json = format!(r#"{{"rewrites": [{{"source": "{source}", "destination": "/about.html"}}]}}"#);
            let files = MemoryFiles::new(&[("vercel.json", json.as_str())]);
            let refused = resolve_config(&SOURCES, &files);
            let Err(ConfigError::Invalid { file, message }) = refused else {
                panic!("{source}: {refused:?}")
            };
            assert_eq!(file, "vercel.json");
            assert_eq!(message, format!("`{source}`: {why}"));
        }
    }

    #[test]
    fn fills_what_vercel_json_leaves_out_from_the_framework() {
        let files = MemoryFiles::new(&[
            ("vercel.json", r#"{"cleanUrls": true}"#),
            ("package.json", r#"{"devDependencies": {"astro": "5"}}"#),
            ("pnpm-lock.yaml", ""),
        ]);
        let spec = resolve_deploy(&SOURCES, &PackageJson, &files, NONE).unwrap().unwrap();
        assert_eq!(spec.source, ConfigKind::Vercel);
        assert!(spec.url_style.clean_urls);
        assert_eq!(spec.build.build_command.as_deref(), Some("pnpm exec astro build"));
        assert_eq!(spec.build.output_directory, Some("dist".into()));
    }

    #[test]
    fn gives_the_framework_vercel_json_names_to_detection() {
        let files = MemoryFiles::new(&[
            ("vercel.json", r#"{"framework": null}"#),
            ("package.json", r#"{"devDependencies": {"vite": "6"}}"#),
        ]);
        let spec = resolve_deploy(&SOURCES, &PackageJson, &files, NONE).unwrap().unwrap();
        assert_eq!(spec.build.framework.as_deref(), Some("other"));
        assert_eq!(spec.build.output_directory, None);
    }

    #[test]
    fn fills_in_nothing_for_a_dockerfile_even_beside_a_package_json() {
        let files = MemoryFiles::new(&[
            ("Dockerfile", "FROM node:22\nCMD node server.js"),
            ("package.json", r#"{"scripts": {"build": "tsc", "start": "node server.js"}}"#),
        ]);
        let spec = resolve_deploy(&[&Procfile, &Dockerfile], &PackageJson, &files, NONE).unwrap().unwrap();
        assert_eq!(spec.source, ConfigKind::Dockerfile);
        assert_eq!((spec.build.install_command, spec.build.build_command), (None, None));
        assert!(spec.services.is_empty());
    }

    #[test]
    fn deploys_a_repository_with_only_a_package_json() {
        let files = MemoryFiles::new(&[("package.json", r#"{"scripts": {"start": "node server.js"}}"#)]);
        let spec = resolve_deploy(&SOURCES, &PackageJson, &files, NONE).unwrap().unwrap();
        assert_eq!(spec.source, ConfigKind::Detected);
        assert_eq!(spec.web().map(|s| s.command.as_str()), Some("npm run start"));
    }

    #[test]
    fn serves_a_repository_with_nothing_to_detect_as_it_is() {
        let files = MemoryFiles::new(&[("index.html", "<h1>hi</h1>")]);
        assert_eq!(resolve_deploy(&SOURCES, &PackageJson, &files, NONE), Ok(None));
    }

    fn project(build: &[(weft_domain::BuildSetting, &str)]) -> ProjectBuild {
        let mut settings = ProjectBuild::default();
        for (setting, value) in build {
            settings.set(*setting, value).unwrap();
        }
        settings
    }

    #[test]
    fn fills_what_vercel_json_leaves_out_from_the_project_before_the_framework() {
        use weft_domain::BuildSetting::{Build, Install, Output};
        let files = MemoryFiles::new(&[
            ("vercel.json", r#"{"buildCommand": "make site"}"#),
            ("package.json", r#"{"devDependencies": {"astro": "5"}}"#),
            ("pnpm-lock.yaml", ""),
        ]);
        let settings =
            project(&[(Install, "pnpm install --prod=false"), (Build, "npm run x"), (Output, "public")]);
        let spec = resolve_deploy(&SOURCES, &PackageJson, &files, &settings).unwrap().unwrap();
        assert_eq!(spec.build.build_command.as_deref(), Some("make site"), "vercel.json wins");
        assert_eq!(spec.build.install_command.as_deref(), Some("pnpm install --prod=false"));
        assert_eq!(spec.build.output_directory, Some("public".into()), "over the framework's dist");
        assert_eq!(spec.build.framework.as_deref(), Some("astro"));
        let warning = &spec.warnings[0];
        assert_eq!((warning.file.as_str(), warning.key.as_str()), ("vercel.json", "buildCommand"));
        assert_eq!(warning.message, "set here, so the project's build command `npm run x` is not used");
    }

    #[test]
    fn builds_a_repository_with_no_config_by_the_projects_settings() {
        use weft_domain::BuildSetting::{Build, Output};
        let files = MemoryFiles::new(&[("README.md", "# site")]);
        let settings = project(&[(Build, "mkdir -p out"), (Output, "out")]);
        let spec = resolve_deploy(&SOURCES, &PackageJson, &files, &settings).unwrap().unwrap();
        assert_eq!(spec.source, ConfigKind::Detected);
        assert_eq!(spec.build.build_command.as_deref(), Some("mkdir -p out"));
        assert_eq!(spec.build.output_directory, Some("out".into()));
        assert!(spec.warnings.is_empty());
    }

    #[test]
    fn serves_the_output_directory_the_project_names_in_place_of_the_frameworks_server() {
        let files = MemoryFiles::new(&[("package.json", r#"{"scripts": {"start": "node server.js"}}"#)]);
        let settings = project(&[(weft_domain::BuildSetting::Output, "dist")]);
        let spec = resolve_deploy(&SOURCES, &PackageJson, &files, &settings).unwrap().unwrap();
        assert_eq!(spec.build.output_directory, Some("dist".into()));
        assert_eq!(spec.web(), None);
    }

    #[test]
    fn passes_over_the_projects_settings_for_a_dockerfile_and_says_so() {
        let files = MemoryFiles::new(&[("Dockerfile", "FROM node:22\nCMD node server.js")]);
        let settings = project(&[(weft_domain::BuildSetting::Build, "npm run build")]);
        let spec = resolve_deploy(&[&Dockerfile], &PackageJson, &files, &settings).unwrap().unwrap();
        assert_eq!(spec.build.build_command, None);
        let warning = &spec.warnings[0];
        assert_eq!((warning.file.as_str(), warning.key.as_str()), ("Dockerfile", "(whole file)"));
        assert!(
            warning.message.ends_with("so the project's build settings are not used"),
            "{}",
            warning.message
        );
    }

    #[test]
    fn uses_a_custom_dockerfile_path_with_repo_root_context_and_no_spurious_warning() {
        let files = MemoryFiles::new(&[
            ("ci_cd/Dockerfile", "FROM node:22-alpine\nCMD [\"node\", \"server.js\"]\n"),
            ("package.json", r#"{"scripts": {"build": "vite build"}}"#),
        ]);
        let settings = project(&[(weft_domain::BuildSetting::Dockerfile, "ci_cd/Dockerfile")]);
        let spec = resolve_deploy(&[&Dockerfile], &PackageJson, &files, &settings).unwrap().unwrap();
        assert_eq!(spec.source, ConfigKind::Dockerfile);
        assert_eq!(spec.build.dockerfile.as_deref(), Some("ci_cd/Dockerfile"));
        assert!(spec.warnings.is_empty(), "dockerfile_path alone does not warn: {:?}", spec.warnings);
    }

    #[test]
    fn fails_when_a_configured_custom_dockerfile_path_is_missing() {
        let files = MemoryFiles::new(&[("package.json", r#"{"scripts": {"build": "vite build"}}"#)]);
        let settings = project(&[(weft_domain::BuildSetting::Dockerfile, "ci_cd/Dockerfile")]);
        let err = resolve_deploy(&[&Dockerfile], &PackageJson, &files, &settings).unwrap_err();
        assert_eq!(
            err,
            ConfigError::Invalid {
                file: "ci_cd/Dockerfile".to_owned(),
                message: "not found in the repository".to_owned(),
            }
        );
    }

    #[test]
    fn skips_root_dockerfile_and_runs_native_detection_when_dockerfile_path_is_none() {
        let files = MemoryFiles::new(&[
            ("Dockerfile", "FROM node:22\nCMD node broken.js\n"),
            (
                "package.json",
                r#"{"scripts": {"build": "nuxt build", "start": "node .output/server/index.mjs"}}"#,
            ),
        ]);
        let settings = project(&[(weft_domain::BuildSetting::Dockerfile, "none")]);
        let spec = resolve_deploy(&[&Dockerfile], &PackageJson, &files, &settings).unwrap().unwrap();
        assert_eq!(spec.source, ConfigKind::Detected);
        assert_eq!(spec.build.dockerfile, None);
        assert_eq!(spec.build.build_command.as_deref(), Some("npm run build"));
    }

    #[test]
    fn projects_node_version_wins_over_engines_node_and_names_what_it_replaced() {
        let files = MemoryFiles::new(&[(
            "package.json",
            r#"{"engines":{"node":"20.x"},"scripts":{"build":"mkdir -p out","start":"node server.js"}}"#,
        )]);
        let settings = project(&[(weft_domain::BuildSetting::Node, "22")]);
        let spec = resolve_deploy(&SOURCES, &PackageJson, &files, &settings).unwrap().unwrap();
        let ask = spec.build.toolchain_ask.as_ref().and_then(|ask| ask.node.as_ref()).expect("node ask");
        assert_eq!(ask.to_string(), "22 (node_version)");
        assert!(
            spec.warnings.iter().any(|w| {
                w.key == "nodeVersion"
                    && w.message.contains("20.x (engines.node)")
                    && w.message.contains("`22`")
            }),
            "{:?}",
            spec.warnings
        );
    }

    #[test]
    fn projects_node_version_pins_an_unpinned_package_json() {
        let files = MemoryFiles::new(&[(
            "package.json",
            r#"{"scripts":{"build":"mkdir -p out","start":"node server.js"}}"#,
        )]);
        let settings = project(&[(weft_domain::BuildSetting::Node, "20.x")]);
        let spec = resolve_deploy(&SOURCES, &PackageJson, &files, &settings).unwrap().unwrap();
        let ask = spec.build.toolchain_ask.as_ref().and_then(|ask| ask.node.as_ref()).expect("node ask");
        assert_eq!(ask.to_string(), "20.x (node_version)");
        assert!(spec.warnings.is_empty(), "{:?}", spec.warnings);
    }
}
