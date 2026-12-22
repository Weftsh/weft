//! The command `weft dev` runs, and who named it. The checkout's own (its `devCommand`, or its framework's `dev`
//! script) is the code someone is about to run anyway. The project's settings may name one too (decision 0098), where
//! the checkout names none, and whoever may change the project can change that from anywhere: it runs on a person's
//! machine once they have said so to that very command, which is then remembered beside their token.

use std::collections::BTreeMap;
use std::path::{Path, PathBuf};

use weft_adapter_config_procfile::Procfile;
use weft_adapter_config_vercel::{PlatformJson, VercelJson};
use weft_adapter_frameworks::PackageJson;
use weft_adapter_fs::FsRepo;
use weft_application::resolve_deploy;
use weft_contracts::{ApiError, ErrorCode};
use weft_domain::ProjectBuild;
use weft_ports::ConfigSource;

use crate::credentials;
use crate::git::printed;
use crate::whole;

/// What starts the app here.
#[derive(PartialEq, Eq)]
pub(super) struct DevCommand {
    pub command: String,
    /// The run-time variables the checkout's configuration names (decision 0144).
    pub env: BTreeMap<String, String>,
    /// Whether the project's settings name the command, and not the checkout.
    pub from_settings: bool,
}

/// The names of its variables alone: a file kept out of the repository may hold a secret's value.
impl std::fmt::Debug for DevCommand {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        let Self { command, env, from_settings } = self;
        f.debug_struct("DevCommand")
            .field("command", command)
            .field("env", &env.keys().collect::<Vec<_>>())
            .field("from_settings", from_settings)
            .finish()
    }
}

/// The command a deploy of this folder would run for development: its configuration's, the project's own (decision
/// 0098), or its framework's.
pub(super) fn find(folder: &Path, settings: &ProjectBuild) -> Result<DevCommand, ApiError> {
    let found = resolve(folder, settings)?;
    let (command, env) = found.ok_or_else(|| {
        ApiError::new(
            ErrorCode::InvalidInput,
            "no dev command here: add a `dev` script to package.json or `devCommand` to platform.json, or set the \
             project's with `weft projects update --dev-command`",
        )
    })?;
    let from_settings = settings.dev_command.as_ref() == Some(&command) && {
        let own = ProjectBuild { dev_command: None, ..settings.clone() };
        resolve(folder, &own)?.is_none_or(|(own, _)| own != command)
    };
    Ok(DevCommand { command, env, from_settings })
}

type Resolved = Option<(String, BTreeMap<String, String>)>;

fn resolve(folder: &Path, settings: &ProjectBuild) -> Result<Resolved, ApiError> {
    let sources: [&dyn ConfigSource; 3] = [&PlatformJson, &VercelJson, &Procfile];
    // The folder as part of its git checkout, as a build sees it: a monorepo's app takes its workspace's manager.
    let here = folder.canonicalize().unwrap_or_else(|_| folder.to_path_buf());
    let top = printed(&here, &["rev-parse", "--show-toplevel"]).map_or_else(|| here.clone(), PathBuf::from);
    let spec = resolve_deploy(&sources, &PackageJson, &FsRepo::within(&top, &here), settings)
        .map_err(|e| ApiError::new(ErrorCode::InvalidInput, e.to_string()))?;
    Ok(spec.and_then(|spec| Some((spec.build.dev_command?, spec.env))))
}

/// The commands a person let run, by control plane and then by project.
type Accepted = BTreeMap<String, BTreeMap<String, String>>;

/// Refuses a command the project's settings name until the person has said yes to it, which `accept` does.
pub(super) fn agreed(
    env: &impl Fn(&str) -> Option<String>,
    api: &str,
    project: &str,
    found: &DevCommand,
    accept: bool,
) -> Result<(), ApiError> {
    if !found.from_settings {
        return Ok(());
    }
    let failed = |e: std::io::Error| {
        ApiError::new(ErrorCode::Internal, format!("cannot keep which commands may run here: {e}"))
    };
    let kept_in = credentials::dir(env).map(|dir| dir.join("dev-commands.json"));
    let mut accepted: Accepted =
        kept_in.as_deref().map_or_else(|| Ok(Accepted::new()), whole::read_json).map_err(failed)?;
    let api = api.trim_end_matches('/');
    if accepted.get(api).and_then(|projects| projects.get(project)) == Some(&found.command) {
        return Ok(());
    }
    if !accept {
        let command = &found.command;
        return Err(ApiError::new(
            ErrorCode::InvalidInput,
            format!(
                "{project}'s dev command is set on the project, not in this folder, so whoever may change the project \
                 chose it: `{command}`. To run it on this machine, `weft dev {project} --accept-command`, which is \
                 remembered until the command changes"
            ),
        ));
    }
    accepted.entry(api.to_owned()).or_default().insert(project.to_owned(), found.command.clone());
    match kept_in {
        Some(path) => whole::write_json(&path, &accepted).map_err(failed),
        // Nowhere to remember it: run this once.
        None => Ok(()),
    }
}

#[cfg(test)]
mod tests {
    use weft_testkit::TempDir;

    use super::*;

    #[test]
    fn runs_a_workspace_app_with_the_workspace_s_package_manager() {
        let checkout = TempDir::new("dev-workspace");
        let web = checkout.path().join("apps/web");
        std::fs::create_dir_all(&web).unwrap();
        std::fs::write(checkout.path().join("pnpm-lock.yaml"), "").unwrap();
        std::fs::write(web.join("package.json"), r#"{"scripts":{"dev":"vite"}}"#).unwrap();
        assert_eq!(
            find(&web, &ProjectBuild::default()).unwrap().command,
            "npm run dev",
            "not a git checkout yet"
        );
        let init =
            std::process::Command::new("git").arg("init").arg("-q").arg(checkout.path()).status().unwrap();
        assert!(init.success());
        assert_eq!(find(&web, &ProjectBuild::default()).unwrap().command, "pnpm run dev");
    }

    #[test]
    fn gives_the_app_the_variables_its_vercel_json_names_as_vercel_dev_does() {
        let folder = TempDir::new("dev-env");
        let config =
            r#"{"devCommand": "vite", "env": {"GREETING": "hello"}, "build": {"env": {"BUILT": "1"}}}"#;
        std::fs::write(folder.path().join("vercel.json"), config).unwrap();
        let found = find(folder.path(), &ProjectBuild::default()).unwrap();
        assert_eq!(found.command, "vite");
        assert_eq!(
            found.env,
            BTreeMap::from([("GREETING".to_owned(), "hello".to_owned())]),
            "not the build's"
        );
        let shown = format!("{found:?}");
        assert!(
            shown.contains("GREETING") && !shown.contains("hello"),
            "a variable's value is shown: {shown}"
        );
    }

    #[test]
    fn says_whether_the_project_s_settings_name_the_command() {
        let folder = TempDir::new("dev-whose");
        let theirs =
            |command: &str| ProjectBuild { dev_command: Some(command.to_owned()), ..Default::default() };
        assert!(find(folder.path(), &theirs("make dev")).unwrap().from_settings, "nothing here names one");
        std::fs::write(folder.path().join("package.json"), r#"{"scripts":{"dev":"vite"}}"#).unwrap();
        assert!(find(folder.path(), &theirs("make dev")).unwrap().from_settings, "over the framework's");
        assert!(!find(folder.path(), &theirs("npm run dev")).unwrap().from_settings, "the framework's own");
        std::fs::write(folder.path().join("vercel.json"), r#"{"devCommand": "vite"}"#).unwrap();
        let own = find(folder.path(), &theirs("make dev")).unwrap();
        assert!(!own.from_settings && own.command == "vite", "vercel.json wins over the settings");
    }
}
