//! `weft dev`: the app on this machine, with its project's preview variables over those its config file names for it
//! (`vercel.json`'s `env`, as `vercel dev` gives them, decision 0144), at a URL named like its preview (decision 0033): `http://<branch>--<project>.localhost`, with no port when this machine lets `weft` listen
//! on port 80, and with the app's own port otherwise. The command is the one a deploy would find: `vercel.json`'s
//! `devCommand`, the project's own (decision 0098), or the framework's `dev` script.

use std::collections::BTreeMap;
use std::io::{BufRead, BufReader, Write};
use std::net::{TcpListener, TcpStream};
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};

use weft_adapter_config_procfile::Procfile;
use weft_adapter_config_vercel::{PlatformJson, VercelJson};
use weft_adapter_frameworks::PackageJson;
use weft_adapter_fs::FsRepo;
use weft_application::resolve_deploy;
use weft_contracts::{ApiError, EnvValues, ErrorCode, ProjectView};
use weft_domain::{BranchLabel, ProjectBuild};
use weft_ports::ConfigSource;

use crate::client::{Client, segment};
use crate::git::printed;

/// Runs the app until it stops; its exit code.
pub(crate) fn dev(
    client: &Client,
    project: &str,
    folder: &Path,
    out: &mut dyn Write,
) -> Result<i32, ApiError> {
    let view: ProjectView = client.get(&format!("/v1/projects/{}", segment(project)))?;
    let (command, config_env) = dev_command(folder, &view.build)?;
    let values: EnvValues = client.get(&format!("/v1/projects/{}/env/values/preview", segment(project)))?;
    // `symbolic-ref` names the branch even before its first commit; a detached HEAD has none.
    let branch = printed(folder, &["symbolic-ref", "--quiet", "--short", "HEAD"]);
    let host = host(project, branch.as_deref(), &view.production_branch);
    let port = free_port()?;
    let url = if forward(80, port) { format!("http://{host}") } else { format!("http://{host}:{port}") };
    let count = values.values.len();
    let _ = writeln!(out, "{project} runs at {url}, with its {count} preview variables: {command}");
    // One pipe for both streams, in the order they were written (as builds run).
    // nosemgrep: shell-script-built-from-values -- the project's own dev command, on the developer's machine
    let mut child = Command::new("sh")
        .arg("-c")
        .arg(format!("exec 2>&1; {command}"))
        .current_dir(folder)
        .envs(&config_env)
        .envs(&values.values)
        .env("PORT", port.to_string())
        .stdout(Stdio::piped())
        .spawn()
        .map_err(|e| ApiError::new(ErrorCode::Internal, format!("`{command}` did not start: {e}")))?;
    if let Some(stdout) = child.stdout.take() {
        for line in BufReader::new(stdout).lines().map_while(Result::ok) {
            let _ = writeln!(out, "{line}");
            let _ = out.flush();
        }
    }
    let status = child.wait().map_err(|e| ApiError::new(ErrorCode::Internal, e.to_string()))?;
    Ok(status.code().unwrap_or(1))
}

/// `<branch>--<project>.localhost`, or `<project>.localhost` on the project's production branch, as previews are
/// named.
fn host(project: &str, branch: Option<&str>, production_branch: &str) -> String {
    match branch {
        Some(branch) if branch == production_branch => format!("{project}.localhost"),
        Some(branch) => format!("{}--{project}.localhost", BranchLabel::from_branch(branch)),
        None => format!("local--{project}.localhost"),
    }
}

/// The command a deploy of this folder would run for development: its configuration's, the project's own (decision
/// 0098), or its framework's; with the run-time variables its configuration names.
fn dev_command(
    folder: &Path,
    settings: &ProjectBuild,
) -> Result<(String, BTreeMap<String, String>), ApiError> {
    let sources: [&dyn ConfigSource; 3] = [&PlatformJson, &VercelJson, &Procfile];
    // The folder as part of its git checkout, as a build sees it: a monorepo's app takes its workspace's manager.
    let here = folder.canonicalize().unwrap_or_else(|_| folder.to_path_buf());
    let top = printed(&here, &["rev-parse", "--show-toplevel"]).map_or_else(|| here.clone(), PathBuf::from);
    let spec = resolve_deploy(&sources, &PackageJson, &FsRepo::within(&top, &here), settings)
        .map_err(|e| ApiError::new(ErrorCode::InvalidInput, e.to_string()))?;
    spec.and_then(|spec| Some((spec.build.dev_command?, spec.env))).ok_or_else(|| {
        ApiError::new(
            ErrorCode::InvalidInput,
            "no dev command here: add a `dev` script to package.json or `devCommand` to platform.json, or set the \
             project's with `weft projects update --dev-command`",
        )
    })
}

/// A port nothing listens on now, for the app.
fn free_port() -> Result<u16, ApiError> {
    let listener = TcpListener::bind(("127.0.0.1", 0))
        .map_err(|e| ApiError::new(ErrorCode::Internal, format!("no free port: {e}")))?;
    listener.local_addr().map(|a| a.port()).map_err(|e| ApiError::new(ErrorCode::Internal, e.to_string()))
}

/// Forwards `from` on this machine to the app on `to`, byte for byte (WebSockets too), while `weft dev` runs;
/// whether `from` could be listened on.
fn forward(from: u16, to: u16) -> bool {
    let Ok(listener) = TcpListener::bind(("127.0.0.1", from)) else { return false };
    std::thread::spawn(move || {
        for visitor in listener.incoming().map_while(Result::ok) {
            std::thread::spawn(move || {
                let Ok(app) = TcpStream::connect(("127.0.0.1", to)) else { return };
                let (Ok(mut visitor_in), Ok(mut app_in)) = (visitor.try_clone(), app.try_clone()) else {
                    return;
                };
                let (mut visitor_out, mut app_out) = (visitor, app);
                std::thread::spawn(move || std::io::copy(&mut app_in, &mut visitor_out));
                let _ = std::io::copy(&mut visitor_in, &mut app_out);
            });
        }
    });
    true
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn names_the_local_url_as_the_preview_is_named() {
        assert_eq!(host("shop", Some("feature/login"), "main"), "feature-login--shop.localhost");
        assert_eq!(host("shop", Some("main"), "main"), "shop.localhost");
        assert_eq!(host("shop", None, "main"), "local--shop.localhost");
    }

    #[test]
    fn runs_a_workspace_app_with_the_workspace_s_package_manager() {
        let checkout = weft_testkit::TempDir::new("dev-workspace");
        let web = checkout.path().join("apps/web");
        std::fs::create_dir_all(&web).unwrap();
        std::fs::write(checkout.path().join("pnpm-lock.yaml"), "").unwrap();
        std::fs::write(web.join("package.json"), r#"{"scripts":{"dev":"vite"}}"#).unwrap();
        assert_eq!(
            dev_command(&web, &ProjectBuild::default()).unwrap().0,
            "npm run dev",
            "not a git checkout yet"
        );
        let init = Command::new("git").arg("init").arg("-q").arg(checkout.path()).status().unwrap();
        assert!(init.success());
        assert_eq!(dev_command(&web, &ProjectBuild::default()).unwrap().0, "pnpm run dev");
    }

    #[test]
    fn gives_the_app_the_variables_its_vercel_json_names_as_vercel_dev_does() {
        let folder = weft_testkit::TempDir::new("dev-env");
        let config =
            r#"{"devCommand": "vite", "env": {"GREETING": "hello"}, "build": {"env": {"BUILT": "1"}}}"#;
        std::fs::write(folder.path().join("vercel.json"), config).unwrap();
        let (command, env) = dev_command(folder.path(), &ProjectBuild::default()).unwrap();
        assert_eq!(command, "vite");
        assert_eq!(env, BTreeMap::from([("GREETING".to_owned(), "hello".to_owned())]), "not the build's");
    }

    #[test]
    fn names_the_projects_own_production_branch_as_production_is_named() {
        assert_eq!(host("shop", Some("master"), "master"), "shop.localhost");
        assert_eq!(host("shop", Some("main"), "master"), "main--shop.localhost");
    }
}
