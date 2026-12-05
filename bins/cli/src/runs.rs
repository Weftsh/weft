//! `weft run` and `weft runs get` (decision 0083): a shell command run once against a deployment, on the server
//! that runs its app, followed to its end; the CLI exits with the command's own exit code.

use std::io::Write;
use std::time::Duration;

use clap::Subcommand;
use weft_contracts::{ApiError, ErrorCode, RunOutput, RunView, StartRun};

use crate::client::{Client, segment};

#[derive(Debug, Subcommand)]
pub enum RunsCommand {
    /// Read a run: how far it has got, its exit code once it ends, and what it printed, with secrets redacted
    Get {
        /// The project's name
        project: String,
        /// The run's id, from `weft run`
        id: String,
        /// Only lines after this one (a `seq`, or `next` from `--json`)
        #[arg(long)]
        after: Option<u64>,
    },
}

/// How long a follower waits before asking again when nothing new was printed.
const QUIET: Duration = Duration::from_millis(500);

/// `weft run`: starts the command, then prints what it prints as it prints it and exits with its exit code. With
/// `detach`, says which run it started and leaves it. With `json`, prints the run and every line once it ends.
pub(crate) fn run(
    client: &Client,
    project: &str,
    start: &StartRun,
    (detach, json): (bool, bool),
    out: &mut dyn Write,
    err: &mut dyn Write,
) -> Result<i32, ApiError> {
    let run: RunView = client.post(&format!("/v1/projects/{}/runs", segment(project)), start)?;
    if detach {
        let text = if json {
            serde_json::to_string_pretty(&run).unwrap_or_default()
        } else {
            format!(
                "Started {id}: `{command}` against {deployment} on {server}.\nRead it with `weft runs get {project} \
                 {id}`.",
                id = run.id,
                command = run.command,
                deployment = run.deployment,
                server = run.server,
            )
        };
        write(out, &text)?;
        return Ok(0);
    }
    let (mut after, mut kept) = (0, Vec::new());
    loop {
        let read = output(client, project, &run.id, Some(after))?;
        after = read.next;
        if !json {
            for line in &read.lines {
                write(out, &line.text)?;
            }
        }
        // Its server sends every line before it reports the end, so an ended run has nothing more to come once a
        // read after its end finds nothing.
        let (ended, quiet) = (read.run.ended(), read.lines.is_empty());
        kept.extend(read.lines);
        if ended && quiet {
            if json {
                let whole = RunOutput { run: read.run.clone(), lines: kept, next: after };
                write(out, &serde_json::to_string_pretty(&whole).unwrap_or_default())?;
            }
            if let (None, Some(why)) = (read.run.exit_code, &read.run.detail) {
                let _ = writeln!(err, "error: {why}");
            }
            return Ok(exit_code(&read.run));
        }
        if quiet {
            std::thread::sleep(QUIET);
        }
    }
}

/// The CLI's exit code for a run that ended: the command's own, or, when it never ran to its end, the code for
/// something unavailable.
fn exit_code(run: &RunView) -> i32 {
    match run.exit_code {
        Some(code) => code,
        None if run.state == "succeeded" => 0,
        None => ErrorCode::Unavailable.exit_code(),
    }
}

/// `weft runs get`: the run, then each line it printed after `after`.
pub(crate) fn get(
    client: &Client,
    command: &RunsCommand,
    json: bool,
    out: &mut dyn Write,
) -> Result<(), ApiError> {
    let RunsCommand::Get { project, id, after } = command;
    let read = output(client, project, id, *after)?;
    if json {
        return write(out, &serde_json::to_string_pretty(&read).unwrap_or_default());
    }
    let run = &read.run;
    let how = match (&run.detail, run.state.as_str()) {
        (Some(detail), _) => format!("failed: {detail}"),
        (None, state) => state.to_owned(),
    };
    write(out, &format!("{} {how}\n`{}` against {} on {}", run.id, run.command, run.deployment, run.server))?;
    for line in &read.lines {
        write(out, &line.text)?;
    }
    Ok(())
}

fn output(client: &Client, project: &str, id: &str, after: Option<u64>) -> Result<RunOutput, ApiError> {
    let after = after.map(|seq| format!("?after={seq}")).unwrap_or_default();
    client.get(&format!("/v1/projects/{}/runs/{}{after}", segment(project), segment(id)))
}

fn write(out: &mut dyn Write, text: &str) -> Result<(), ApiError> {
    writeln!(out, "{text}")
        .and_then(|()| out.flush())
        .map_err(|e| ApiError::new(ErrorCode::Internal, format!("cannot write output: {e}")))
}
