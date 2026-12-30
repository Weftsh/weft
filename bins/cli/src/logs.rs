//! `weft logs --follow`, the newest lines and then each new one as it arrives, and `weft logs --whole`, every line
//! the project's servers keep (decision 0085), read from each server's router through the link the control plane
//! signs for it, and merged by time.

use std::io::{BufRead, BufReader, Read, Write};

use weft_contracts::{ApiError, ErrorCode, LogView, RouterLinks};
use weft_ports::at_most;
use weft_reach::Trust;

use crate::ahead::read_ahead;
use crate::client::segment;
use crate::{Cli, Command, Open, connect, link, output};

/// Where a page of a project's newest lines is read.
pub(crate) fn path(project: &str, lines: usize, after: Option<u64>) -> String {
    let after = after.map_or_else(String::new, |seq| format!("&after={seq}"));
    format!("/v1/projects/{}/logs?lines={lines}{after}", segment(project))
}

/// `weft logs --follow` or `weft logs --whole`, which print as they read rather than once at the end.
pub(crate) fn run(
    cli: &Cli,
    env: &impl Fn(&str) -> Option<String>,
    open: Open<'_>,
    out: &mut dyn Write,
    err: &mut dyn Write,
) -> i32 {
    let Command::Logs { project, lines, after, whole, .. } = &cli.command else { return 2 };
    let read = link::project_or_linked(project.clone(), &link::folder(env)).and_then(|project| {
        let client = connect(cli, env)?;
        if *whole {
            let links: RouterLinks = client.get(&format!("/v1/projects/{}/logs/whole", segment(&project)))?;
            whole_log(&project, links, cli.json, open, out, err)
        } else {
            follow(&client, &project, *lines, *after, cli.json, out)
        }
    });
    match read {
        Ok(()) => 0,
        Err(error) => {
            let _ = writeln!(err, "error: {}", error.message);
            error.code.exit_code()
        }
    }
}

/// Prints the newest lines, then new ones as they arrive, until interrupted or the control plane stops answering.
fn follow(
    client: &crate::client::Client,
    project: &str,
    lines: usize,
    mut after: Option<u64>,
    json: bool,
    out: &mut dyn Write,
) -> Result<(), ApiError> {
    loop {
        let view: LogView = client.get(&path(project, lines, after))?;
        for line in &view.lines {
            let printed =
                if json { serde_json::to_string(line).unwrap_or_default() } else { output::log_line(line) };
            if writeln!(out, "{printed}").and_then(|()| out.flush()).is_err() {
                return Ok(());
            }
        }
        after = Some(view.next);
        std::thread::sleep(std::time::Duration::from_secs(1));
    }
}

/// With `--json`, the links themselves; otherwise every server's lines, merged by time as they are read. A server
/// whose link could not be read is named, and the lines of the others are printed all the same. Each is read ahead: the
/// one whose turn is last may wait for as long as the others take to print.
fn whole_log(
    project: &str,
    links: RouterLinks,
    json: bool,
    open: Open<'_>,
    out: &mut dyn Write,
    err: &mut dyn Write,
) -> Result<(), ApiError> {
    if json {
        let text = serde_json::to_string_pretty(&links).unwrap_or_default();
        return writeln!(out, "{text}").map_err(|e| ApiError::new(ErrorCode::Internal, e.to_string()));
    }
    if links.links.is_empty() {
        return Err(ApiError::new(
            ErrorCode::NotFound,
            format!("no server routes an app of {project}, so none keeps a whole log of it"),
        ));
    }
    let mut failed = Vec::new();
    let mut readers = Vec::new();
    for link in links.links {
        match open(&link.url) {
            Ok(body) => {
                let body: Box<dyn Read> = Box::new(read_ahead(body));
                readers.push((link.server, BufReader::new(body)));
            }
            Err(why) => failed.push(format!("{}: {why}", link.server)),
        }
    }
    failed.extend(merge(readers, out));
    for failure in &failed {
        let _ = writeln!(err, "{failure}");
    }
    if failed.is_empty() {
        Ok(())
    } else {
        Err(ApiError::new(ErrorCode::Unavailable, "the whole log lacks the lines of the servers above"))
    }
}

/// Writes the lines of every reader (each oldest first, `<time> <process> <text>`) oldest first, an earlier
/// reader's first at the same time, until all end or `out` stops taking them. What each reader that broke off
/// said, by its server.
fn merge(readers: Vec<(String, BufReader<Box<dyn Read>>)>, out: &mut dyn Write) -> Vec<String> {
    let mut failed = Vec::new();
    let mut readers: Vec<_> = readers.into_iter().map(|(server, reader)| (server, reader, None)).collect();
    for (server, reader, head) in &mut readers {
        *head = next_line(server, reader, &mut failed);
    }
    loop {
        let oldest = readers
            .iter_mut()
            .filter(|(_, _, head)| head.is_some())
            .min_by(|(_, _, a), (_, _, b)| time(a.as_deref()).cmp(time(b.as_deref())));
        let Some((server, reader, head)) = oldest else { return failed };
        let line = head.take().unwrap_or_default();
        if writeln!(out, "{line}").is_err() {
            return failed;
        }
        *head = next_line(server, reader, &mut failed);
    }
}

fn next_line(server: &str, reader: &mut impl BufRead, failed: &mut Vec<String>) -> Option<String> {
    let mut line = String::new();
    match reader.read_line(&mut line) {
        Ok(0) => None,
        Ok(_) => Some(line.trim_end_matches(['\n', '\r']).to_owned()),
        Err(error) => {
            failed.push(format!("{server}: the log broke off: {error}"));
            None
        }
    }
}

/// A line's time, its first word: ISO 8601 in UTC with milliseconds, so they compare as text.
fn time(line: Option<&str>) -> &str {
    line.and_then(|line| line.split(' ').next()).unwrap_or_default()
}

/// The most one server's answer may be: twice the whole log it keeps of a project (decision 0085), its largest. Past it
/// the log has broken off, and says so: a log cut there in silence reads as one that ends there.
const MOST_OF_A_SERVER: u64 = 512 * 1024 * 1024;

/// How long one server's answer may take to read, someone paging through it among them.
const READ_WITHIN: std::time::Duration = std::time::Duration::from_secs(6 * 60 * 60);

/// Reads a whole log's link: its body when the router answers 200, following no redirect. Through `via`
/// (`WEFT_LINKS_VIA`, `http://203.0.113.9:8080`) when given, with the link's host as the `Host`, for a server whose
/// names do not resolve to it yet. What went wrong never repeats the link, since its grant opens the log for five
/// minutes.
pub(crate) fn open(url: &str, via: Option<&str>, trust: &Trust) -> Result<Box<dyn Read + Send>, String> {
    open_at_most(url, via, trust, MOST_OF_A_SERVER)
}

fn open_at_most(
    url: &str,
    via: Option<&str>,
    trust: &Trust,
    most: u64,
) -> Result<Box<dyn Read + Send>, String> {
    let agent = trust.agent(|config| {
        config.http_status_as_error(false).max_redirects(0).timeout_global(Some(READ_WITHIN))
    });
    let request = match via.zip(url.strip_prefix("https://").and_then(|rest| rest.split_once('/'))) {
        Some((via, (host, path))) => {
            agent.get(format!("{}/{path}", via.trim_end_matches('/'))).header("host", host)
        }
        None => agent.get(url),
    };
    match request.call() {
        Ok(response) if response.status() == 200 => {
            Ok(Box::new(at_most(response.into_body().into_reader(), most)))
        }
        Ok(response) => Err(format!("its router answered {}", response.status().as_u16())),
        Err(error) => {
            let said = error.to_string();
            Err(if said.contains("grant=") { "its router could not be reached".to_owned() } else { said })
        }
    }
}

#[cfg(test)]
#[path = "logs_tests.rs"]
mod tests;
