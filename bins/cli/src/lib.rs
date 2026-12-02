//! The `weft` command. `run` takes everything from outside as arguments (argv, environment, output
//! streams), so tests drive it exactly as a shell would.

mod args;
mod client;
mod mcp;
mod output;

use std::io::{BufRead, Write};

use clap::Parser;
use weft_contracts::{
    ApiError, CreateProject, DeploymentView, ErrorCode, ProjectView, ServerView, StartDeploy,
};

pub use args::{Cli, Command, DeploymentsCommand, ProjectsCommand, ServersCommand};
use client::{Client, segment};

pub const DEFAULT_API: &str = "http://127.0.0.1:4700";

/// Runs one command and returns the process exit code. `input` is read only by `weft mcp`.
pub fn run(
    argv: impl IntoIterator<Item = String>,
    env: impl Fn(&str) -> Option<String>,
    input: &mut dyn BufRead,
    out: &mut dyn Write,
    err: &mut dyn Write,
) -> i32 {
    let cli = match Cli::try_parse_from(argv) {
        Ok(cli) => cli,
        Err(error) => {
            let rendered = error.render().to_string();
            let stream: &mut dyn Write = if error.use_stderr() { err } else { out };
            let _ = write!(stream, "{rendered}");
            return error.exit_code();
        }
    };
    if matches!(cli.command, Command::Mcp) {
        return serve_mcp(&cli, &env, input, out, err);
    }
    let json = cli.json;
    let result = execute(cli, &env).and_then(|done| {
        let text = if json { output::json(&done) } else { output::text(&done) };
        writeln!(out, "{text}")
            .map_err(|e| ApiError::new(ErrorCode::Internal, format!("cannot write output: {e}")))
    });
    match result {
        Ok(()) => 0,
        Err(error) => {
            if json {
                let _ = writeln!(out, "{}", output::json_error(&error));
            }
            let _ = writeln!(err, "error: {}", error.message);
            error.code.exit_code()
        }
    }
}

/// What a command produced, for `output` to print.
#[derive(Debug)]
pub(crate) enum Done {
    Created(ProjectView),
    Project(ProjectView),
    Projects(Vec<ProjectView>),
    Deploying(String, DeploymentView),
    Deployments(Vec<DeploymentView>),
    Live(String, DeploymentView),
    /// The servers, and the time now (milliseconds since the epoch) for "last seen".
    Servers(Vec<ServerView>, u64),
}

fn connect(cli: &Cli, env: &impl Fn(&str) -> Option<String>) -> Result<Client, ApiError> {
    let api = cli.api.clone().or_else(|| env("WEFT_API_URL")).unwrap_or_else(|| DEFAULT_API.to_owned());
    let token = cli.token.clone().or_else(|| env("WEFT_TOKEN")).ok_or_else(|| {
        ApiError::new(ErrorCode::Unauthorized, "no API token: pass --token or set WEFT_TOKEN")
    })?;
    Ok(Client::new(&api, &token))
}

fn serve_mcp(
    cli: &Cli,
    env: &impl Fn(&str) -> Option<String>,
    input: &mut dyn BufRead,
    out: &mut dyn Write,
    err: &mut dyn Write,
) -> i32 {
    let client = match connect(cli, env) {
        Ok(client) => client,
        Err(error) => {
            let _ = writeln!(err, "error: {}", error.message);
            return error.code.exit_code();
        }
    };
    match mcp::serve(input, out, &|op, inputs| client.operation(op, inputs)) {
        Ok(()) => 0,
        Err(error) => {
            let _ = writeln!(err, "error: the MCP connection failed: {error}");
            ErrorCode::Unavailable.exit_code()
        }
    }
}

fn execute(cli: Cli, env: &impl Fn(&str) -> Option<String>) -> Result<Done, ApiError> {
    let client = connect(&cli, env)?;
    match cli.command {
        Command::Projects(ProjectsCommand::Create { name, repo }) => {
            client.post("/v1/projects", &CreateProject { name, repo }).map(Done::Created)
        }
        Command::Projects(ProjectsCommand::List) => client.get("/v1/projects").map(Done::Projects),
        Command::Projects(ProjectsCommand::Get { name }) => {
            client.get(&format!("/v1/projects/{}", segment(&name))).map(Done::Project)
        }
        Command::Deploy { project, branch, commit } => client
            .post(&format!("/v1/projects/{}/deployments", segment(&project)), &StartDeploy { branch, commit })
            .map(|d| Done::Deploying(project, d)),
        Command::Deployments(DeploymentsCommand::List { project }) => {
            client.get(&format!("/v1/projects/{}/deployments", segment(&project))).map(Done::Deployments)
        }
        Command::Promote { project, deployment } => {
            let path =
                format!("/v1/projects/{}/deployments/{}/promote", segment(&project), segment(&deployment));
            client.post(&path, &serde_json::json!({})).map(|d| Done::Live(project, d))
        }
        Command::Servers(ServersCommand::List) => {
            client.get("/v1/servers").map(|s| Done::Servers(s, now_millis()))
        }
        Command::Mcp => Err(ApiError::new(ErrorCode::Internal, "`weft mcp` is served by run")),
        Command::Rollback { project } => client
            .post(&format!("/v1/projects/{}/rollback", segment(&project)), &serde_json::json!({}))
            .map(|d| Done::Live(project, d)),
    }
}

fn now_millis() -> u64 {
    let since = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).unwrap_or_default();
    u64::try_from(since.as_millis()).unwrap_or(u64::MAX)
}
