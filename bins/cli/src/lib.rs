//! The `weft` command. `run` takes everything from outside as arguments (argv, environment, output
//! streams), so tests drive it exactly as a shell would.

mod abuse;
mod access;
mod agents;
mod ahead;
mod alerts;
mod app_key;
mod args;
mod args_blobs;
mod args_deployments;
mod args_firewall;
mod args_jobs;
mod args_marketplace;
mod args_networks;
mod args_project;
mod args_servers;
mod billing;
mod blobs;
mod changes;
mod client;
mod clock;
mod clouds;
mod credentials;
mod deploy;
mod dev;
mod diagnose;
mod domain_words;
mod done;
mod edge;
mod firewall;
mod folder;
mod full_metrics;
mod git;
mod import_words;
mod jobs;
mod link;
mod login;
mod logs;
mod marketplace;
mod mcp;
mod members;
mod metrics;
mod networks;
mod output;
mod output_env;
mod previews;
mod project_commands;
mod project_words;
mod reference;
mod referrals;
mod running;
mod runs;
mod screen;
mod secret;
mod secret_key;
mod servers;
mod share_links;
mod storage;
mod tables;
mod tokens;
mod typed;
mod uptime;
mod webhooks;
mod whole;
mod within;

use std::io::{BufRead, Write};

use weft_contracts::{ApiError, ErrorCode, ImportVercel, StartRun};

pub use args::{
    AccessCommand, BlobsCommand, BypassCommand, Cli, CloudsCommand, Command, DeploymentsCommand,
    DomainsCommand, EnvCommand, FirewallCommand, GithubCommand, ImportCommand, JobsCommand,
    MarketplaceCommand, MembersCommand, NetworksCommand, PreviewsCommand, ProjectsCommand, TokensCommand,
    command_for,
};
use client::{Client, segment};
pub(crate) use clock::now_millis;
pub(crate) use done::{Done, LoggedIn};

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
    let via = env("WEFT_LINKS_VIA");
    run_with(argv, env, input, out, err, &|url| logs::open(url, via.as_deref()))
}

/// What reads a link a server's router answers (a whole log's): its body, or why not.
pub type Open<'a> = &'a dyn Fn(&str) -> Result<Box<dyn std::io::Read + Send>, String>;

/// `run`, reading routers' links with `open`: tests reach their own routers by the names the links give.
pub fn run_with(
    argv: impl IntoIterator<Item = String>,
    env: impl Fn(&str) -> Option<String>,
    input: &mut dyn BufRead,
    out: &mut dyn Write,
    err: &mut dyn Write,
    open: Open<'_>,
) -> i32 {
    let argv: Vec<String> = argv.into_iter().collect();
    let (out, err) = (&mut screen::Screen::new(out), &mut screen::Screen::new(err));
    let cli = match typed::command_line(&argv) {
        Ok(cli) => cli,
        Err(error) => {
            let stream: &mut dyn Write = if error.use_stderr() { err } else { out };
            let _ = write!(stream, "{}", error.render());
            return error.exit_code();
        }
    };
    out.reader = screen::Reader::of(&cli);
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
    if let Command::Dev(args) = &cli.command {
        return dev::run(&cli, args, &env, out, err);
    }
    if matches!(cli.command, Command::Logs { follow: true, .. } | Command::Logs { whole: true, .. }) {
        return logs::run(&cli, &env, open, out, err);
    }
    if matches!(cli.command, Command::Metrics { full: true, .. }) {
        return full_metrics::run(&cli, &env, open, out, err);
    }
    if matches!(cli.command, Command::Run { .. } | Command::Runs(_)) {
        return run_command(&cli, &env, out, err);
    }
    if let Command::Login { no_browser } = cli.command {
        let api = api_url(&cli, &env);
        // Asked first: a file the token cannot be added to is said before the person signs in, not after.
        let kept = credentials::token(&env, &api).map_err(|error| unread(&error));
        let logged_in = kept.and_then(|_| login::login(&api, !no_browser, out)).and_then(|signed| {
            credentials::save(&env, &api, &signed.token)
                .map(|path| {
                    let kept_in = path.display().to_string();
                    let (login, expires_at, days) = (signed.login, signed.expires_at, signed.days);
                    Done::LoggedIn(LoggedIn { login, kept_in, expires_at, days })
                })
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
    client.post("/v1/import/vercel", &request).map(|r| Done::Imported(Box::new(r)))
}

fn api_url(cli: &Cli, env: &impl Fn(&str) -> Option<String>) -> String {
    cli.api.clone().or_else(|| env("WEFT_API_URL")).unwrap_or_else(|| DEFAULT_API.to_owned())
}

/// A client with the first token found: `--token`, then `WEFT_TOKEN`, then the one `weft login` kept.
fn connect(cli: &Cli, env: &impl Fn(&str) -> Option<String>) -> Result<Client, ApiError> {
    let api = api_url(cli, env);
    let token = match cli.token.clone().or_else(|| env("WEFT_TOKEN")) {
        Some(token) => token,
        None => credentials::token(env, &api).map_err(|error| unread(&error))?.ok_or_else(|| {
            ApiError::new(
                ErrorCode::Unauthorized,
                "no API token: run `weft login`, pass --token or set WEFT_TOKEN",
            )
        })?,
    };
    Ok(Client::new(&api, &token).with_idempotency_key(cli.idempotency_key.clone()))
}

fn unread(error: &std::io::Error) -> ApiError {
    ApiError::new(ErrorCode::Internal, format!("cannot read the token `weft login` kept: {error}"))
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
        Command::Networks(command) => networks::execute(&client, command),
        Command::Marketplace(command) => marketplace::execute(&client, command, env, input),
        Command::Jobs(command) => jobs::execute(&client, command, env, &folder),
        Command::Blobs(command) => blobs::execute(&client, command, env, &folder),
        Command::Clouds(command) => clouds::execute(&client, command, env, input),
        Command::Storage(command) => storage::execute(&client, command, env, input),
        Command::Edge(args) => edge::execute(&client, args.command),
        Command::Billing(args) => billing::execute(&client, args.command),
        Command::Referrals(args) => referrals::execute(&client, args.command.as_ref()),
        Command::Alerts(args) => alerts::execute(&client, args.command),
        Command::Webhooks(args) => webhooks::execute(&client, args.command),
        Command::Activity => client.get("/v1/activity").map(Done::Activity),
        Command::Github(GithubCommand::Repos) => client.get("/v1/github/repositories").map(Done::GitHubRepos),
        Command::Servers(command) => servers::execute(&client, command, env, input),
        Command::Agents(command) => agents::execute(&client, command),
        Command::SecretKey(args) => secret_key::execute(&client, args.command),
        Command::Abuse(args) => abuse::execute(&client, args.command),
        Command::Share { project, branch, days } => access::share(&client, &project, branch, days),
        Command::ShareLinks(args) => share_links::execute(&client, args.command),
        Command::AppKey(args) => app_key::execute(&client, args.command),
        Command::Members(command) => members::execute(&client, command),
        Command::Login { .. } | Command::Logout | Command::Run { .. } | Command::Runs(_) => {
            Err(ApiError::new(ErrorCode::Internal, "this command is handled by run"))
        }
        Command::Env(command) => project_commands::env(&client, command, input, &folder),
        Command::Bypass(command) => project_commands::bypass(&client, command),
        Command::Domains(command) => project_commands::domains(&client, command),
        Command::Logs { project, lines, after, .. } => {
            let project = named(project)?;
            client.get(&logs::path(&project, lines, after)).map(|view| Done::Logs(project, view))
        }
        Command::Metrics { project, deployment, minutes, .. } => {
            project_commands::metrics(&client, named(project)?, deployment.as_deref(), minutes)
        }
        Command::Uptime { project } => project_commands::uptime(&client, named(project)?),
        Command::Projects(command) => project_commands::projects(&client, command),
        Command::Deploy(args) => {
            let project = named(args.project.clone())?;
            deploy::execute(&client, args, project, &folder)
        }
        Command::Uploads(command) => {
            let args::UploadsCommand::Create { project, .. } = &command;
            let project = named(project.clone())?;
            deploy::uploads(&client, command, &project)
        }
        Command::Deployments(DeploymentsCommand::List { project }) => {
            let project = named(project)?;
            client.get(&format!("/v1/projects/{}/deployments", segment(&project))).map(Done::Deployments)
        }
        Command::Deployments(DeploymentsCommand::Logs { project, deployment, lines, after }) => {
            project_commands::build_log(&client, &project, deployment, lines, after)
        }
        Command::Previews(command) => previews::execute(&client, command),
        Command::Promote { project, deployment } => project_commands::promote(&client, project, &deployment),
        Command::Mcp | Command::Reference | Command::Dev(_) => Err(ApiError::new(
            ErrorCode::Internal,
            "`weft mcp`, `weft reference` and `weft dev` are answered by run",
        )),
        Command::Rollback { project } => project_commands::rollback(&client, named(project)?),
    }
}

/// `weft run` and `weft runs get`, which print as the command prints and exit with its exit code.
fn run_command(
    cli: &Cli,
    env: &impl Fn(&str) -> Option<String>,
    out: &mut dyn Write,
    err: &mut dyn Write,
) -> i32 {
    let ran = connect(cli, env).and_then(|client| match &cli.command {
        Command::Run { project, command, deployment, detach } => {
            let start = StartRun { command: command.clone(), deployment: deployment.clone() };
            runs::run(&client, project, &start, (*detach, cli.json), out, err)
        }
        Command::Runs(command) => runs::get(&client, command, cli.json, out).map(|()| 0),
        _ => Err(ApiError::new(ErrorCode::Internal, "not a run")),
    });
    match ran {
        Ok(code) => code,
        Err(error) => {
            if cli.json {
                let _ = writeln!(out, "{}", output::json_error(&error));
            }
            let _ = writeln!(err, "error: {}", error.message);
            error.code.exit_code()
        }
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

/// [`run_with`], as if the time were `now_ms` (milliseconds since the epoch) wherever a command says how long ago
/// something was, so what it prints is the same from one day to the next: for tests that hold its output whole.
pub fn run_at(
    now_ms: u64,
    argv: impl IntoIterator<Item = String>,
    env: impl Fn(&str) -> Option<String>,
    input: &mut dyn BufRead,
    out: &mut dyn Write,
    err: &mut dyn Write,
    open: Open<'_>,
) -> i32 {
    clock::at(now_ms, || run_with(argv, env, input, out, err, open))
}

#[cfg(test)]
#[path = "lib_tests.rs"]
mod tests;

#[cfg(test)]
#[path = "site_captures_tests.rs"]
mod site_captures_tests;
#[cfg(test)]
#[path = "site_tools_tests.rs"]
mod site_tools_tests;
#[cfg(test)]
#[path = "skill_tests.rs"]
mod skill_tests;

#[cfg(test)]
#[path = "install_tests.rs"]
mod install_tests;
