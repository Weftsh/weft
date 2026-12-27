//! `servers.connect`, `servers.install_script` and `servers.install` (decision 0016, with a one-time password since
//! decision 0070), `servers.remove` (decision 0063), `servers.label` and `servers.weft_logs` (decision 0939).
//! `servers.list` is `server_list`.

use axum::extract::rejection::JsonRejection;
use axum::extract::{Path, State};
use axum::http::StatusCode;
use axum::{Extension, Json};
use weft_application::{
    CloudError, LabelServerError, Release, RemoveError, SendLinesError, TakenOff, UNINSTALL_BY_HAND,
};
use weft_contracts::{
    ConnectServer, ErrorCode, InstallScript, InstallServer, LabelServer, LinesFrom, SendWeftLogs,
    ServerConnected, ServerInstalled, ServerRemoved, ServerView, ServerWeftLogs,
};
use weft_domain::allowance::Added;
use weft_domain::{Caller, ShownConnection, SshTarget, TeamId};

use super::Team;
use super::failure::Failure;
use crate::audit::AlsoNamed;
use crate::state::{AppState, Stores};
use crate::writing::writing;

pub(super) async fn connect<S: Stores>(
    State(state): State<AppState<S>>,
    Team(team): Team,
    body: Result<Json<ConnectServer>, JsonRejection>,
) -> Result<(StatusCode, Json<ServerConnected>), Failure> {
    let Json(input) = body?;
    // A third server needs the plan (decision 0087).
    let cap = state.may_add_server(&team).await?;
    let connecting = state.connect();
    let (user, port) = (input.user.as_deref(), input.port.as_deref());
    let keep_key = input.keep_key.unwrap_or(false);
    let connect = connecting.connect(&team, cap, &input.host, user, port, keep_key);
    let connection = writing(super::allowance::within(&state, &team, Added::Server, connect)).await?;
    let connection = ShownConnection::from(connection);
    let target = &connection.target;
    Ok((
        StatusCode::CREATED,
        Json(ServerConnected {
            id: connection.id.to_string(),
            ssh: format!("{}@{}:{}", target.user, target.host, target.port),
            add_key: add_key(&connection).unwrap_or_default(),
            install: format!("weft servers install {}", connection.id),
            public_key: connection.public_key.unwrap_or_default(),
        }),
    ))
}

/// The command that adds the server's own public key to the user Weft connects as, while Weft holds one.
pub(super) fn add_key(connection: &ShownConnection) -> Option<String> {
    Some(add_key_to(&connection.target, connection.public_key.as_ref()?))
}

/// The command that adds `public_key` to the user Weft connects to `target` as.
pub(super) fn add_key_to(target: &SshTarget, public_key: &str) -> String {
    format!("{} \"mkdir -p ~/.ssh && echo '{public_key}' >> ~/.ssh/authorized_keys\"", ssh_to(target))
}

/// The command that installs Weft on the server over a person's own SSH, for as long as `add_key` is given. It holds no
/// key: the CLI asks for the script, which does, with the person's own token.
pub(super) fn install_command(connection: &ShownConnection) -> Option<String> {
    connection.public_key.as_ref()?;
    let ShownConnection { id, target, .. } = connection;
    let shell = if target.user == "root" { "bash" } else { "sudo -n bash" };
    Some(format!("weft servers install-script {id} | {} {shell}", ssh_to(target)))
}

/// How a person signs in to `target` with their own SSH.
fn ssh_to(target: &SshTarget) -> String {
    if target.port == 22 {
        format!("ssh {}@{}", target.user, target.host)
    } else {
        format!("ssh -p {} {}@{}", target.port, target.user, target.host)
    }
}

/// What every server's install is given: where its agent calls, the server's install key, and what to download.
pub(super) fn release<'a, S: Stores>(state: &'a AppState<S>, team: &'a TeamId) -> Release<'a> {
    Release {
        control_plane: &state.public_url,
        keys: state.server_keys.as_ref(),
        team,
        releases: &state.releases_url,
        version: &state.release_version,
        release_key: crate::release_key::release_key(),
        stamp: crate::install_stamp::install_stamp(state.clock.now()),
    }
}

pub(super) async fn install_script_of<S: Stores>(
    State(state): State<AppState<S>>,
    Team(team): Team,
    Path(id): Path<String>,
) -> Result<Json<InstallScript>, Failure> {
    let connection = state.connect().connection(&team, &id).await?;
    let script = release(&state, &team)
        .script_for(&connection.id)
        .map_err(|e| Failure::new(ErrorCode::Unavailable, e.to_string()))?;
    Ok(Json(InstallScript { id: connection.id.to_string(), script }))
}

/// Installs Weft on the server over SSH: checks it first, and installs nothing on a server that cannot run it.
/// With a one-time password, Weft signs in with it once to add its key (decision 0070), and keeps it nowhere.
pub(super) async fn install<S: Stores>(
    State(state): State<AppState<S>>,
    Team(team): Team,
    Extension(caller): Extension<Caller>,
    Path(id): Path<String>,
    body: Result<Option<Json<InstallServer>>, JsonRejection>,
) -> Result<Json<ServerInstalled>, Failure> {
    let InstallServer { password, keep_key } = body?.map(|Json(input)| input).unwrap_or_default();
    let by = caller.named();
    let ssh = state.ssh(&team, &id, &by, "installing Weft");
    let (release, keep_key) = (release(&state, &team), keep_key.unwrap_or(false));
    let installed = state.install(&ssh).install(&id, &release, password.as_deref(), keep_key).await?;
    Ok(Json(ServerInstalled {
        id: installed.server.to_string(),
        system: installed.check.system,
        arch: installed.check.arch.as_str().to_owned(),
        warnings: installed.check.warnings,
        log: installed.log,
        keeps_ssh_key: Some(installed.keeps_key),
    }))
}

/// Removes a server Weft did not make in a cloud: one it did is destroyed there instead (`servers.destroy`).
pub(super) async fn remove<S: Stores>(
    State(state): State<AppState<S>>,
    Team(team): Team,
    Extension(caller): Extension<Caller>,
    Path(id): Path<String>,
) -> Result<Json<ServerRemoved>, Failure> {
    match state.clouds(&team).server(&id).await {
        Ok(made) => {
            let cloud = made.kind.as_str().to_owned();
            return Err(RemoveError::MadeInCloud { server: id, cloud }.into());
        }
        Err(CloudError::NoSuchServer(_)) => {}
        Err(other) => return Err(other.into()),
    }
    let repoint = super::drain::forwarded_by(&state, &team, &id).await?;
    let bucket_key = super::storage::held_by(&state, &team, &id).await?;
    let by = caller.named();
    let ssh = state.ssh(&team, &id, &by, "removing the server");
    let taken_off = state.removal(&ssh).remove(&team, &id, state.clock.now()).await?;
    let done = matches!(taken_off, TakenOff::Done | TakenOff::KeyLeft { .. });
    let left = match taken_off {
        TakenOff::Done | TakenOff::NeverInstalled => None,
        TakenOff::KeyLeft { line, why } => Some(format!(
            "Weft could not take its SSH key off {id} ({why}), and holds it no more: remove this line from \
             ~/.ssh/authorized_keys there:\n  {line}"
        )),
        TakenOff::Not(why) => Some(format!(
            "Weft could not take itself off {id} ({why}): run `{UNINSTALL_BY_HAND}` on it to stop its agent, router \
             and apps and remove what they kept"
        )),
    };
    Ok(Json(ServerRemoved { id, taken_off: done, left, repoint, bucket_key }))
}

/// Sets what a server takes, and shows it as `weft servers list` would.
pub(super) async fn label<S: Stores>(
    State(state): State<AppState<S>>,
    Team(team): Team,
    Path(id): Path<String>,
    body: Result<Json<LabelServer>, JsonRejection>,
) -> Result<Json<ServerView>, Failure> {
    let Json(input) = body?;
    state.servers().label(&team, &id, &input.labels).await.map_err(|error| {
        let code = match &error {
            LabelServerError::Label(_) => ErrorCode::InvalidInput,
            LabelServerError::NoSuchServer(_) => ErrorCode::NotFound,
            LabelServerError::Unavailable(_) => ErrorCode::Unavailable,
        };
        Failure::new(code, error.to_string())
    })?;
    let Json(views) = super::server_list::list(State(state), Team(team)).await?;
    views
        .into_iter()
        .find(|view| view.id == id)
        .map(Json)
        .ok_or_else(|| Failure::new(ErrorCode::NotFound, format!("no server {id}")))
}

/// Switches whether Weft's own lines may be taken from a server: the team's consent, read for every batch (`weft_lines`).
/// Off is never refused for what this control plane sends, only on where it takes none.
pub(super) async fn weft_logs<S: Stores>(
    State(state): State<AppState<S>>,
    Team(team): Team,
    Path(id): Path<String>,
    body: Result<Json<SendWeftLogs>, JsonRejection>,
) -> Result<(Extension<AlsoNamed>, Json<ServerWeftLogs>), Failure> {
    let Json(input) = body?;
    let on = match input.weft_logs.as_str() {
        "on" => true,
        "off" => false,
        other => return Err(Failure::new(ErrorCode::InvalidInput, format!("`{other}` is not on or off"))),
    };
    let from = state.server_lines.as_ref().and_then(|lines| LinesFrom::level(lines.level()));
    let says = match (on, from) {
        (false, _) => stopped(&id),
        (true, Some(from)) => sent_from(&id, from),
        (true, None) => {
            let why = "this control plane does not send its own log lines to PostHog, so it takes none from a server: \
                       whoever runs it turns that on with WEFT_POSTHOG_LOGS=1";
            return Err(Failure::new(ErrorCode::Conflict, why));
        }
    };
    state.servers().send_lines(&team, &id, on).await.map_err(|error| {
        let code = match &error {
            SendLinesError::NoSuchServer(_) => ErrorCode::NotFound,
            SendLinesError::Removed(_) => ErrorCode::Conflict,
            SendLinesError::Unavailable(_) => ErrorCode::Unavailable,
        };
        Failure::new(code, error.to_string())
    })?;
    // The activity log names the operation and its path alone, which are the same both ways.
    let also = AlsoNamed(format!("switched {}", if on { "on" } else { "off" }));
    Ok((Extension(also), Json(ServerWeftLogs { id, weft_logs: on, says })))
}

/// What a team agrees to, as it is told.
fn sent_from(id: &str, from: LinesFrom) -> String {
    let which = match from {
        LinesFrom::Error => "errors",
        LinesFrom::Warn | LinesFrom::Unknown => "warnings and errors",
        LinesFrom::Info => "information, warnings and errors",
    };
    format!(
        "Weft's own agent and router on {id} send their log lines ({which}) to this control plane, which passes them on \
         to the PostHog project of whoever runs it.\n\
         Not sent: your apps' logs, build output, variables, request paths and visitors' addresses.\n\
         A server whose agent is older sends nothing until it has taken a newer release.\n\
         No release of Weft's agent or router sends these lines yet: a server sends nothing until it has taken one that \
         does.\n\
         To stop it: `weft servers weft-logs {id} off`"
    )
}

fn stopped(id: &str) -> String {
    format!(
        "None of the log lines of Weft's own agent and router on {id} are passed on. Those that were stay in the \
         PostHog project they went to."
    )
}
