//! The `weft` command. `run` takes everything from outside as arguments (argv, environment, output
//! streams), so tests drive it exactly as a shell would.

mod access;
mod args;
mod args_blobs;
mod args_deployments;
mod args_firewall;
mod args_jobs;
mod args_project;
mod args_servers;
mod blobs;
mod changes;
mod client;
mod clouds;
mod credentials;
mod dev;
mod done;
mod firewall;
mod jobs;
mod link;
mod login;
mod mcp;
mod metrics;
mod output;
mod project_commands;
mod reference;
mod secret;
mod storage;
mod tables;
mod tokens;
mod uptime;

use std::io::{BufRead, Write};

use clap::Parser;
use weft_contracts::{
    AddMember, ApiError, ConnectServer, CreateProject, ErrorCode, ImportVercel, LogView, StartDeploy,
    UpdateProject,
};

pub use args::{
    AccessCommand, BlobsCommand, BypassCommand, Cli, CloudsCommand, Command, DeploymentsCommand,
    DomainsCommand, EnvCommand, FirewallCommand, GithubCommand, ImportCommand, JobsCommand, MembersCommand,
    ProjectsCommand, ServersCommand, TokensCommand,
};
use client::{Client, segment};
pub(crate) use done::Done;

pub const DEFAULT_API: &str = "http://127.0.0.1:4700";

/// Runs one command and returns the process exit code. `input` is read by `weft mcp`, and by `weft env set`
/// when the value is not on the command line.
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
    // Needs no control plane: it is the contract this binary was built with.
    if matches!(cli.command, Command::Reference) {
        return match write!(out, "{}", reference::markdown()) {
            Ok(()) => 0,
            Err(_) => 1,
        };
    }
    if let Command::Dev { project } = &cli.command {
        let ran = connect(&cli, &env).and_then(|client| {
            let folder = link::folder(&env);
            let project = link::project_or_linked(project.clone(), &folder)?;
            dev::dev(&client, &project, &folder, out)
        });
        return ran.unwrap_or_else(|error| {
            let _ = writeln!(err, "error: {}", error.message);
            error.code.exit_code()
        });
    }
    if matches!(cli.command, Command::Logs { follow: true, .. }) {
        return follow_logs(&cli, &env, out, err);
    }
    if let Command::Login { no_browser } = cli.command {
        let api = api_url(&cli, &env);
        let logged_in = login::login(&api, !no_browser, out).and_then(|(login, token)| {
            credentials::save(&env, &api, &token)
                .map(|path| Done::LoggedIn(login, path.display().to_string()))
                .map_err(|e| {
                    ApiError::new(
                        ErrorCode::Internal,
                        format!("signed in, but the token could not be kept: {e}"),
                    )
                })
        });
        return finish(cli.json, logged_in, out, err);
    }
    let json = cli.json;
    let done = execute(cli, &env, input);
    finish(json, done, out, err)
}

/// Prints what a command did (or why it failed) and gives the exit code.
fn finish(json: bool, done: Result<Done, ApiError>, out: &mut dyn Write, err: &mut dyn Write) -> i32 {
    let result = done.and_then(|done| {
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

/// `weft import vercel`: the Vercel token from `VERCEL_TOKEN`, or read from the input, never from the
/// command line, where shell history would keep it.
fn execute_import(
    client: &Client,
    command: ImportCommand,
    env: &impl Fn(&str) -> Option<String>,
    input: &mut dyn BufRead,
) -> Result<Done, ApiError> {
    let ImportCommand::Vercel { vercel_project, team, name } = command;
    let vercel_token = secret::read(env, "VERCEL_TOKEN", input, "Vercel token")?;
    let request = ImportVercel { vercel_project, vercel_token, vercel_team: team, name };
    client.post("/v1/import/vercel", &request).map(Done::Imported)
}

fn api_url(cli: &Cli, env: &impl Fn(&str) -> Option<String>) -> String {
    cli.api.clone().or_else(|| env("WEFT_API_URL")).unwrap_or_else(|| DEFAULT_API.to_owned())
}

/// A client with the first token found: `--token`, then `WEFT_TOKEN`, then the one `weft login` kept.
fn connect(cli: &Cli, env: &impl Fn(&str) -> Option<String>) -> Result<Client, ApiError> {
    let api = api_url(cli, env);
    let token = cli
        .token
        .clone()
        .or_else(|| env("WEFT_TOKEN"))
        .or_else(|| credentials::token(env, &api))
        .ok_or_else(|| {
            ApiError::new(
                ErrorCode::Unauthorized,
                "no API token: run `weft login`, pass --token or set WEFT_TOKEN",
            )
        })?;
    Ok(Client::new(&api, &token).with_idempotency_key(cli.idempotency_key.clone()))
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

fn execute_projects(client: &Client, command: ProjectsCommand) -> Result<Done, ApiError> {
    match command {
        ProjectsCommand::Create { name, repo, root_directory } => {
            client.post("/v1/projects", &CreateProject { name, repo, root_directory }).map(Done::Created)
        }
        ProjectsCommand::Update { name, root_directory, freeze_previews, freeze_production } => {
            let changed = done::Changed {
                root: root_directory.is_some(),
                freeze: freeze_previews.is_some() || freeze_production.is_some(),
            };
            let update = UpdateProject { root_directory, freeze_previews, freeze_production };
            let updated = client.put(&format!("/v1/projects/{}", segment(&name)), &update);
            updated.map(|project| Done::Updated(project, changed))
        }
        ProjectsCommand::List => client.get("/v1/projects").map(Done::Projects),
        ProjectsCommand::Get { name } => {
            client.get(&format!("/v1/projects/{}", segment(&name))).map(Done::Project)
        }
    }
}

fn execute(
    cli: Cli,
    env: &impl Fn(&str) -> Option<String>,
    input: &mut dyn BufRead,
) -> Result<Done, ApiError> {
    if matches!(cli.command, Command::Logout) {
        let api = api_url(&cli, env);
        return credentials::forget(env, &api)
            .map(Done::LoggedOut)
            .map_err(|e| ApiError::new(ErrorCode::Internal, format!("cannot forget the token: {e}")));
    }
    let client = connect(&cli, env)?;
    let folder = link::folder(env);
    let named = |project: Option<String>| link::project_or_linked(project, &folder);
    match cli.command {
        Command::Link { project } => link::link(&client, &folder, project)
            .map(|(name, path)| Done::Linked(name, path.display().to_string())),
        Command::Whoami => client.get("/v1/me").map(|who| Done::WhoAmI(who, now_millis())),
        Command::Tokens(command) => tokens::execute(&client, command),
        Command::Import(command) => execute_import(&client, command, env, input),
        Command::Access(command) => access::execute(&client, command),
        Command::Firewall(command) => firewall::execute(&client, command),
        Command::Jobs(command) => jobs::execute(&client, command, env, &folder),
        Command::Blobs(command) => blobs::execute(&client, command, env, &folder),
        Command::Clouds(command) => clouds::execute(&client, command, env, input),
        Command::Storage(command) => storage::execute(&client, command, env, input),
        Command::Activity => client.get("/v1/activity").map(Done::Activity),
        Command::Github(GithubCommand::Repos) => client.get("/v1/github/repositories").map(Done::GitHubRepos),
        Command::Servers(command) => execute_servers(&client, command),
        Command::Share { project, branch, days } => access::share(&client, &project, branch, days),
        Command::Members(MembersCommand::Add { login }) => {
            client.post("/v1/members", &AddMember { login }).map(Done::MemberAdded)
        }
        Command::Members(MembersCommand::List) => client.get("/v1/members").map(Done::Members),
        Command::Members(MembersCommand::Remove { login }) => {
            client.delete(&format!("/v1/members/{}", segment(&login))).map(Done::MemberRemoved)
        }
        Command::Login { .. } | Command::Logout => {
            Err(ApiError::new(ErrorCode::Internal, "`weft login` and `weft logout` are handled by run"))
        }
        Command::Env(command) => project_commands::env(&client, command, input, &folder),
        Command::Bypass(command) => project_commands::bypass(&client, command),
        Command::Domains(command) => project_commands::domains(&client, command),
        Command::Logs { project, lines, after, .. } => {
            let project = named(project)?;
            client.get(&logs_path(&project, lines, after)).map(|view| Done::Logs(project, view))
        }
        Command::Metrics { project, deployment, minutes } => {
            project_commands::metrics(&client, named(project)?, deployment.as_deref(), minutes)
        }
        Command::Uptime { project } => project_commands::uptime(&client, named(project)?),
        Command::Projects(command) => execute_projects(&client, command),
        Command::Deploy { project, branch, commit, dry_run } => {
            let project = named(project)?;
            let path = format!("/v1/projects/{}/deployments", segment(&project));
            let deploy = StartDeploy { branch, commit, dry_run };
            if dry_run {
                client.post(&path, &deploy).map(|plan| Done::DeployPlan(project, plan))
            } else {
                client.post(&path, &deploy).map(|d| Done::Deploying(project, d))
            }
        }
        Command::Deployments(DeploymentsCommand::List { project }) => {
            let project = named(project)?;
            client.get(&format!("/v1/projects/{}/deployments", segment(&project))).map(Done::Deployments)
        }
        Command::Deployments(DeploymentsCommand::Logs { project, deployment, lines, after }) => {
            project_commands::build_log(&client, &project, deployment, lines, after)
        }
        Command::Promote { project, deployment } => {
            let path =
                format!("/v1/projects/{}/deployments/{}/promote", segment(&project), segment(&deployment));
            client.post(&path, &serde_json::json!({})).map(|d| Done::Live(project, d))
        }
        Command::Mcp | Command::Reference | Command::Dev { .. } => Err(ApiError::new(
            ErrorCode::Internal,
            "`weft mcp`, `weft reference` and `weft dev` are answered by run",
        )),
        Command::Rollback { project } => {
            let project = named(project)?;
            client
                .post(&format!("/v1/projects/{}/rollback", segment(&project)), &serde_json::json!({}))
                .map(|d| Done::Live(project, d))
        }
    }
}

fn logs_path(project: &str, lines: usize, after: Option<u64>) -> String {
    let after = after.map_or_else(String::new, |seq| format!("&after={seq}"));
    format!("/v1/projects/{}/logs?lines={lines}{after}", segment(project))
}

/// `weft logs --follow`: prints the newest lines, then new ones as they arrive, until interrupted or the
/// control plane stops answering.
fn follow_logs(
    cli: &Cli,
    env: &impl Fn(&str) -> Option<String>,
    out: &mut dyn Write,
    err: &mut dyn Write,
) -> i32 {
    let Command::Logs { project, lines, after, .. } = &cli.command else { return 2 };
    let fail = |err: &mut dyn Write, error: ApiError| {
        let _ = writeln!(err, "error: {}", error.message);
        error.code.exit_code()
    };
    let project = match link::project_or_linked(project.clone(), &link::folder(env)) {
        Ok(project) => project,
        Err(error) => return fail(err, error),
    };
    let project = &project;
    let client = match connect(cli, env) {
        Ok(client) => client,
        Err(error) => return fail(err, error),
    };
    let mut after = *after;
    loop {
        let view: LogView = match client.get(&logs_path(project, *lines, after)) {
            Ok(view) => view,
            Err(error) => return fail(err, error),
        };
        for line in &view.lines {
            let printed = if cli.json {
                serde_json::to_string(line).unwrap_or_default()
            } else {
                output::log_line(line)
            };
            if writeln!(out, "{printed}").and_then(|()| out.flush()).is_err() {
                return 0;
            }
        }
        after = Some(view.next);
        std::thread::sleep(std::time::Duration::from_secs(1));
    }
}

/// `weft servers`: the servers apps run on.
fn execute_servers(client: &Client, command: ServersCommand) -> Result<Done, ApiError> {
    match command {
        ServersCommand::List => client.get("/v1/servers").map(|s| Done::Servers(s, now_millis())),
        ServersCommand::Connect { host, user, port } => {
            client.post("/v1/servers", &ConnectServer { host, user, port }).map(Done::ServerConnected)
        }
        ServersCommand::InstallScript { id } => {
            client.get(&format!("/v1/servers/{}/install-script", segment(&id))).map(Done::InstallScript)
        }
        ServersCommand::Install { id } => client
            .post(&format!("/v1/servers/{}/install", segment(&id)), &serde_json::json!({}))
            .map(Done::Installed),
        ServersCommand::Create { provider } => clouds::create(client, &provider),
        ServersCommand::Destroy { id } => clouds::destroy(client, &id),
        ServersCommand::Label { id, labels } => client
            .put(&format!("/v1/servers/{}/labels", segment(&id)), &weft_contracts::LabelServer { labels })
            .map(|server| Done::Servers(vec![server], now_millis())),
    }
}

/// A value from standard input, without the newline that ends it (`echo $SECRET | weft env set ...`).
pub(crate) fn read_value(input: &mut dyn BufRead) -> Result<String, ApiError> {
    let mut value = String::new();
    input.read_to_string(&mut value).map_err(|e| {
        ApiError::new(ErrorCode::InvalidInput, format!("cannot read the value from standard input: {e}"))
    })?;
    let trimmed = value.strip_suffix('\n').map(|v| v.strip_suffix('\r').unwrap_or(v)).unwrap_or(&value);
    Ok(trimmed.to_owned())
}

pub(crate) fn now_millis() -> u64 {
    let since = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).unwrap_or_default();
    u64::try_from(since.as_millis()).unwrap_or(u64::MAX)
}

#[cfg(test)]
mod tests {
    use super::read_value;

    #[test]
    fn reads_a_value_from_standard_input_without_its_line_ending() {
        for (input, value) in
            [("s3cret\n", "s3cret"), ("s3cret\r\n", "s3cret"), ("two\nlines\n", "two\nlines")]
        {
            assert_eq!(read_value(&mut input.as_bytes()).unwrap(), value);
        }
    }
}

#[cfg(test)]
#[path = "skill_tests.rs"]
mod skill_tests;
