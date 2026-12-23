//! `weft dev`: the app on this machine, with its project's preview variables over those its config file names for it
//! (`vercel.json`'s `env`, as `vercel dev` gives them, decision 0144), at a URL named like its preview (decision 0033):
//! `http://<branch>--<project>.localhost`, with no port when this machine lets `weft` listen on port 80, and with the
//! app's own port otherwise. The command is the one a deploy would find: `vercel.json`'s `devCommand`, the project's
//! own (decision 0098), or the framework's `dev` script.
//!
//! In a deploy a project's settings act inside a container; here they act as the person, beside their keys. So the
//! variables that steer the programs that start the app, and not the app, are left out and named, and a command the
//! project's settings name runs only once the person has said yes to it (decision 0033, changed 21 December 2026).

use std::collections::BTreeMap;
use std::io::{BufRead, BufReader, Write};
use std::net::{TcpListener, TcpStream};
use std::path::Path;
use std::process::{Child, Command, Stdio};

use clap::Args;
use weft_contracts::{ApiError, EnvValues, ErrorCode, ProjectView};
use weft_domain::BranchLabel;
use weft_domain::local_env::LocalEnv;

use crate::args::Cli;
use crate::client::segment;
use crate::git::printed;
use crate::link;

#[path = "dev_command.rs"]
mod dev_command;

#[derive(Debug, Args)]
pub struct DevArgs {
    /// The project's name [default: the one `weft link` linked this folder to]
    pub project: Option<String>,
    /// Give the app these preview variables too, comma-separated, of those left out because they steer the programs on
    /// this machine before the app starts, such as NODE_OPTIONS
    #[arg(long, value_name = "NAMES", value_delimiter = ',')]
    pub allow_env: Vec<String>,
    /// Run the dev command set on the project, where this folder names none, and remember it until it changes
    #[arg(long)]
    pub accept_command: bool,
}

/// Runs the app until it stops; its exit code, or that of why it did not start.
pub(crate) fn run(
    cli: &Cli,
    args: &DevArgs,
    env: &impl Fn(&str) -> Option<String>,
    out: &mut dyn Write,
    err: &mut dyn Write,
) -> i32 {
    dev(cli, args, env, out).unwrap_or_else(|error| {
        let _ = writeln!(err, "error: {}", error.message);
        error.code.exit_code()
    })
}

fn dev(
    cli: &Cli,
    args: &DevArgs,
    env: &impl Fn(&str) -> Option<String>,
    out: &mut dyn Write,
) -> Result<i32, ApiError> {
    let client = crate::connect(cli, env)?;
    let folder = &link::folder(env);
    let project = &link::project_or_linked(args.project.clone(), folder)?;
    let view: ProjectView = client.get(&format!("/v1/projects/{}", segment(project)))?;
    let found = dev_command::find(folder, &view.build)?;
    dev_command::agreed(env, &crate::api_url(cli, env), project, &found, args.accept_command)?;
    let values: EnvValues = client.get(&format!("/v1/projects/{}/env/values/preview", segment(project)))?;
    let variables = LocalEnv::cleared(values.values, &args.allow_env);
    // `symbolic-ref` names the branch even before its first commit; a detached HEAD has none.
    let branch = printed(folder, &["symbolic-ref", "--quiet", "--short", "HEAD"]);
    let host = host(project, branch.as_deref(), &view.production_branch);
    let port = free_port()?;
    let url = if forward(80, port) { format!("http://{host}") } else { format!("http://{host}:{port}") };
    let (count, command) = (variables.given().len(), &found.command);
    let _ = writeln!(out, "{project} runs at {url}, with its {count} preview variables: {command}");
    if let Some(left_out) = left_out(project, &variables) {
        let _ = writeln!(out, "{left_out}");
    }
    let mut child = start(command, folder, &found.env, &variables, port)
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

/// Starts the app in `folder`, both its streams in one pipe in the order they were written (as builds run). The one
/// place a program on this machine is given a project's variables, so it takes only those cleared for it: over the
/// checkout's own, `config`, and under the port the app is to listen on.
fn start(
    command: &str,
    folder: &Path,
    config: &BTreeMap<String, String>,
    variables: &LocalEnv,
    port: u16,
) -> std::io::Result<Child> {
    // nosemgrep: shell-script-built-from-values -- the checkout's own dev command, or one the person said yes to
    Command::new("sh")
        .arg("-c")
        .arg(format!("exec 2>&1; {command}"))
        .current_dir(folder)
        .envs(config)
        .envs(variables.given())
        .env("PORT", port.to_string())
        .stdout(Stdio::piped())
        .spawn()
}

/// Which preview variables the app was not given, and what to do for one it needs.
fn left_out(project: &str, variables: &LocalEnv) -> Option<String> {
    let names = variables.left_out();
    let first = names.first()?;
    Some(format!(
        "Left out, as they steer the programs on this machine before the app starts: {}. Read them with `weft env pull \
         {project} --environment preview`; to let one through, `weft dev {project} --allow-env {first}`",
        names.join(", ")
    ))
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
#[path = "dev_tests.rs"]
mod steering_tests;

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
    fn names_the_projects_own_production_branch_as_production_is_named() {
        assert_eq!(host("shop", Some("master"), "master"), "shop.localhost");
        assert_eq!(host("shop", Some("main"), "master"), "main--shop.localhost");
    }
}
