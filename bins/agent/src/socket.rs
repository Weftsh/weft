//! Where the router beside the agent asks for apps to be frozen and woken (decision 0017): a Unix socket in
//! the data directory, one JSON command a connection, one answer back. Each connection is served on a
//! thread of its own, so a slow wake does not hold up another app's. The router hands its DNS-01 values here
//! too, which the agent has the control plane publish with its own token (decision 0101): the router has none.
//!
//! The router's boot fences its commands (`specs/tla/FreezeWake.tla`): a hello takes the write lock, so it
//! waits for every command already being carried out and sets the boot; every freeze or wake takes the read
//! lock and is carried out only if it comes from that boot. A command a router sent before it restarted is
//! carried out before the new router hears what is frozen, or not at all.

use std::io::{BufRead, BufReader, Read, Write};
use std::os::unix::net::{UnixListener, UnixStream};
use std::path::Path;
use std::sync::{Arc, PoisonError, RwLock};
use std::thread::JoinHandle;

use weft_contracts::{AgentAnswer, AgentCommand};

use crate::apps::Apps;
use crate::client::Client;

/// The longest command line read: an app's key and a boot are short.
const LONGEST_COMMAND: u64 = 4096;

/// Listens at `path` (replacing a socket an earlier agent left) on a thread of its own.
/// The listener holds the apps weakly: it blocks in `accept` for as long as the process lives, and must not
/// keep the apps, and the runtime that stops their processes when dropped, alive after the agent is gone.
pub(crate) fn listen(apps: &Arc<Apps>, client: Client, path: &Path) -> std::io::Result<JoinHandle<()>> {
    if path.exists() {
        std::fs::remove_file(path)?;
    }
    if let Some(dir) = path.parent() {
        std::fs::create_dir_all(dir)?;
    }
    let listener = UnixListener::bind(path)?;
    #[cfg(unix)]
    std::fs::set_permissions(path, std::os::unix::fs::PermissionsExt::from_mode(0o600))?;
    let boot = Arc::new(RwLock::new(None::<String>));
    let apps = Arc::downgrade(apps);
    Ok(std::thread::spawn(move || {
        for stream in listener.incoming().flatten() {
            let Some(apps) = apps.upgrade() else { return };
            let (boot, client) = (Arc::clone(&boot), client.clone());
            std::thread::spawn(move || serve(&apps, &boot, &client, stream));
        }
    }))
}

fn serve(apps: &Apps, boot: &RwLock<Option<String>>, client: &Client, mut stream: UnixStream) {
    let mut line = String::new();
    let read = BufReader::new((&stream).take(LONGEST_COMMAND)).read_line(&mut line);
    let answer = match read.ok().and_then(|_| serde_json::from_str::<AgentCommand>(&line).ok()) {
        Some(AgentCommand::Publish { name, value }) => said(client.publish_challenge(&name, &value)),
        Some(AgentCommand::TakeBack { name, value }) => said(client.take_back_challenge(&name, &value)),
        Some(command) => carry_out(apps, boot, command),
        None => AgentAnswer::Failed { reason: "not a command".to_owned() },
    };
    if let Ok(mut text) = serde_json::to_string(&answer) {
        text.push('\n');
        // A router that went away does not need the answer: what was done is on disk.
        let _gone = stream.write_all(text.as_bytes());
    }
}

/// What the control plane said to a DNS-01 value, as the router hears it.
fn said(answer: Result<(), weft_contracts::ApiError>) -> AgentAnswer {
    match answer {
        Ok(()) => AgentAnswer::Done,
        Err(error) => {
            AgentAnswer::Failed { reason: format!("the control plane did not take it: {}", error.message) }
        }
    }
}

/// Does what the command says, if it comes from the router that said hello last.
pub(crate) fn carry_out(apps: &Apps, boot: &RwLock<Option<String>>, command: AgentCommand) -> AgentAnswer {
    let (sent_by, app, freeze) = match command {
        AgentCommand::Hello { boot: new } => {
            let mut current = boot.write().unwrap_or_else(PoisonError::into_inner);
            *current = Some(new);
            return AgentAnswer::Hello { frozen: apps.frozen_apps() };
        }
        AgentCommand::Freeze { boot, app } => (boot, app, true),
        AgentCommand::Wake { boot, app } => (boot, app, false),
        AgentCommand::Publish { .. } | AgentCommand::TakeBack { .. } => {
            return AgentAnswer::Failed { reason: "a DNS-01 value goes to the control plane".to_owned() };
        }
    };
    let current = boot.read().unwrap_or_else(PoisonError::into_inner);
    match current.as_deref() {
        Some(heard) if heard == sent_by => {}
        Some(_) => return AgentAnswer::Stale,
        // Restarted: no router has said hello since. It does nothing, and says so, for the router to say hello.
        None => return AgentAnswer::Unheard,
    }
    let done = if freeze { apps.freeze(&app) } else { apps.wake(&app) };
    drop(current);
    match done {
        Ok(()) => AgentAnswer::Done,
        Err(reason) => AgentAnswer::Failed { reason },
    }
}
