//! The tables the CLI prints for people: projects, servers and deployments, in columns.

use weft_contracts::{
    AppView, DeploymentStatus, DeploymentView, DomainView, MoveView, MovingOverView, ProjectView, RunsOnView,
    ServerView,
};
use weft_domain::Timestamp;

use crate::over_memory::ListOf;

pub(crate) fn table(projects: &[ProjectView]) -> String {
    let name_width = projects.iter().map(|p| p.name.len()).max().unwrap_or(0).max(4);
    let repo_width = projects.iter().map(|p| p.repo.len()).max().unwrap_or(0).max(4);
    let mut lines = vec![format!("{:<name_width$}  {:<repo_width$}  URL", "NAME", "REPO")];
    lines.extend(projects.iter().map(|p| {
        // One its team stopped says so (decision 1829).
        let stopped = p.stopped.as_ref().map_or_else(String::new, |s| format!("  {}", s.state.as_str()));
        format!("{:<name_width$}  {:<repo_width$}  {}{stopped}", p.name, p.repo, p.url)
    }));
    lines.join("\n")
}

/// What a server's apps and services set aside, of the memory it has: `768/3936 MB`.
fn memory(server: &ServerView) -> String {
    match (server.reserved_mb, server.memory_mb) {
        (reserved, Some(total)) => format!("{reserved}/{total} MB"),
        (0, None) => String::new(),
        (reserved, None) => format!("{reserved} MB"),
    }
}

pub(crate) fn servers(list: &[ServerView], now: u64) -> String {
    let id_width = list.iter().map(|s| s.id.len()).max().unwrap_or(0).max(2);
    let version_width = list.iter().map(|s| s.agent_version.len()).max().unwrap_or(0).max(5);
    let status_width = list.iter().map(|s| s.status.len()).max().unwrap_or(0).max(6);
    // The address column appears once some agent says where its server is, the memory one once some agent
    // says how much it has, the host one once some server was connected over SSH.
    let address_width = list.iter().filter_map(|s| s.address.as_ref()).map(String::len).max().unwrap_or(0);
    let address_width = if address_width > 0 { address_width.max(7) } else { 0 };
    let memory_width = list.iter().map(|s| memory(s).len()).max().unwrap_or(0);
    let memory_width = if memory_width > 0 { memory_width.max(6) } else { 0 };
    let hosts = list.iter().any(|s| s.host.is_some());
    let mut header =
        format!("{:<id_width$}  {:<version_width$}  {:<status_width$}  LAST SEEN", "ID", "AGENT", "STATUS");
    if address_width > 0 {
        header = format!("{header}  {:<address_width$}", "ADDRESS");
    }
    if memory_width > 0 {
        header = format!("{header}  {:<memory_width$}", "MEMORY");
    }
    let mut lines = vec![if hosts { format!("{header}  HOST") } else { header.trim_end().to_owned() }];
    lines.extend(list.iter().map(|s| {
        let ago = now.saturating_sub(s.last_seen) / 1000;
        let when = match ago {
            // Its agent never called: a server not installed yet, still being made, or removed before either.
            _ if s.last_seen == 0 => "never".to_owned(),
            0..=59 => format!("{ago}s ago"),
            60..=3599 => format!("{}m ago", ago / 60),
            _ => format!("{}h ago", ago / 3600),
        };
        let host = s.host.as_deref().unwrap_or("");
        let address = match address_width {
            0 => String::new(),
            _ => format!("{:<address_width$}  ", s.address.as_deref().unwrap_or("")),
        };
        let memory = if memory_width > 0 { format!("{:<memory_width$}  ", memory(s)) } else { String::new() };
        let row = format!(
            "{:<id_width$}  {:<version_width$}  {:<status_width$}  {when:<9}  {address}{memory}{host}",
            s.id, s.agent_version, s.status
        );
        let row = row.trim_end().to_owned();
        // A server takes prod, preview and build apps until it is labelled: only a narrower one says so.
        let takes =
            (!s.labels.is_empty() && s.labels.len() < 3).then(|| format!("takes {}", s.labels.join(", ")));
        let key = s.add_key.as_ref().map(|command| format!("add its key: {command}"));
        let revoked = (s.ssh_key.as_deref() == Some("revoked")).then(|| "no SSH key".to_owned());
        // A router that has not moved to its agent's release serves on by its own (decision 0115).
        let router = s.router_version.as_ref().filter(|version| **version != s.agent_version);
        let router = router.map(|version| format!("router on {version}"));
        // How many of its apps run or sleep, what is free, and which apps that is room for (decision 0097).
        let states = s.states.as_ref().map(weft_contracts::StatesView::said).filter(|said| !said.is_empty());
        let room = s.room.as_ref().map(|room| room.said(&s.labels));
        let hygiene = s.hygiene.as_ref().map(weft_contracts::HygieneView::said);
        let apps = (!s.apps.is_empty()).then(|| s.apps.join(", "));
        let under: Vec<String> =
            [apps, states, room, hygiene, takes, key, revoked, router].into_iter().flatten().collect();
        let mut row = if under.is_empty() { row } else { format!("{row}\n    {}", under.join("; ")) };
        // Before the agent has called there is only the key to add, which `add_key` says.
        if let Some(kept) = s.keeps_ssh_key.filter(|_| s.last_seen != 0) {
            let keeps = if kept { " and keeps it" } else { "" };
            row.push_str(&format!(
                "\n    Weft holds an SSH key{keeps}: `weft servers revoke-key {}` takes it off",
                s.id
            ));
        }
        // What was switched on, not what is sent: a server's release may be one that sends no lines.
        if s.weft_logs {
            row.push_str(&format!(
                "\n    switched on to send Weft's own log lines to whoever runs the control plane: \
                 `weft servers weft-logs {} off` stops it",
                s.id
            ));
        }
        // Each move and each domain forwarded on a line of its own: the record a person makes copies whole.
        for line in s.moving.iter().map(moving).chain(s.forwards.iter().flat_map(forwards)) {
            row.push_str(&format!("\n    {line}"));
        }
        row
    }));
    lines.join("\n")
}

/// A move under way, and what it waits for now (decision 0071).
fn moving(m: &MoveView) -> String {
    let now = match m.phase.as_str() {
        "booked" => format!("{} is getting its build", m.to),
        "staged" => format!("{} is handing it over", m.from),
        "switched" => format!("{} is starting it", m.to),
        _ => format!("{} forwards its requests until its names point at {}", m.from, m.to),
    };
    format!("moving {} from {} to {}: {now}", m.app, m.from, m.to)
}

/// A custom domain a server forwards after its production moved off it, until its record changes.
fn forwards(domain: &DomainView) -> Vec<String> {
    match domain.records.as_slice() {
        [] => vec![format!(
            "forwards {} until its A record points at the server production runs on, whose agent has not said its \
             address yet",
            domain.domain
        )],
        records => records
            .iter()
            .map(|r| format!("forwards {} until its {} record points at {}", domain.domain, r.kind, r.value))
            .collect(),
    }
}

/// Where a production spread across the team's servers runs (decision 0178): `running on srv_1 and srv_2`, its home
/// first, then each spread not serving yet or any more: `; srv_3 starting`. None while it runs on its home alone.
fn runs_on(on: &[RunsOnView]) -> Option<String> {
    let serves = |r: &&RunsOnView| matches!(r.runs_as.as_str(), "home" | "serving");
    let serving: Vec<String> = on.iter().filter(serves).map(|r| r.server.clone()).collect();
    let others: Vec<String> =
        on.iter().filter(|r| !serves(r)).map(|r| format!("{} {}", r.server, r.runs_as)).collect();
    let mut line = match serving.split_last() {
        None => return None,
        Some((last, [])) => format!("running on {last}"),
        Some((last, rest)) => format!("running on {} and {last}", rest.join(", ")),
    };
    if !others.is_empty() {
        line.push_str(&format!("; {}", others.join(", ")));
    }
    Some(line)
}

/// A failed build's reason on one line: the last line of its output, usually the error itself, after the build server
/// it failed on when it failed on one (decision 0094: `built on srv_b: ...`).
fn failure(error: &str) -> Option<String> {
    let last = error.lines().rev().map(str::trim).find(|line| !line.is_empty())?;
    let server =
        error.strip_prefix("built on ").and_then(|rest| rest.split_once(": ")).map(|(server, _)| server);
    Some(match server {
        Some(server) if !last.starts_with("built on ") => format!("built on {server}: {last}"),
        _ => last.to_owned(),
    })
}

/// The deployments of a project.
pub(crate) fn deployments(of: &ListOf, list: &[DeploymentView]) -> String {
    let id_width = list.iter().map(|d| d.id.len()).max().unwrap_or(0).max(2);
    let branch_width = list.iter().map(|d| d.branch.len()).max().unwrap_or(0).max(6);
    let mut lines = vec![format!("  {:<id_width$}  {:<branch_width$}  {:<8}  URL", "ID", "BRANCH", "STATUS")];
    lines.extend(list.iter().map(|d| {
        // Removed from its branch's address (decision 0258), which production's row does not have.
        let removed = d.removed_at.is_some() && !d.production;
        // A build a server serves says what its app is doing (decision 0097).
        let status = match (d.status, &d.app) {
            _ if removed => "removed",
            (DeploymentStatus::Building, _) => "building",
            (DeploymentStatus::Ready, Some(app)) => app.state.as_str(),
            (DeploymentStatus::Ready, None) => "ready",
            (DeploymentStatus::Failed, _) => "failed",
            (DeploymentStatus::Skipped, _) => "skipped",
        };
        let live = if d.production { "*" } else { " " };
        let mut row =
            format!("{live} {:<id_width$}  {:<branch_width$}  {status:<8}  {}", d.id, d.branch, d.url);
        if removed {
            row = format!("{live} {:<id_width$}  {:<branch_width$}  {status}", d.id, d.branch);
            row.push_str(&format!("\n    removed by {}", d.removed_by.as_deref().unwrap_or("someone")));
        }
        if let Some(at) = d.goes_at {
            let day = Timestamp::from_millis(at).date();
            row.push_str(&format!("\n    goes on {day}: its branch was deleted on GitHub"));
        }
        if let Some(preview) = &d.promoted_from {
            row.push_str(&format!("\n    production's build of {preview}, promoted"));
        }
        if let Some(line) = d.app.as_ref().filter(|_| !removed).and_then(app_note) {
            row.push_str(&format!("\n    {line}"));
        }
        if let Some(line) = crate::over_memory::line(of, d).filter(|_| !removed) {
            row.push_str(&format!("\n    {line}"));
        }
        if let Some(line) = runs_on(&d.runs_on) {
            row.push_str(&format!("\n    {line}"));
        }
        for over in behind(d) {
            row.push_str(&format!("\n    {}", moving_over(over)));
        }
        if let Some(reason) = d.error.as_deref().and_then(failure) {
            row.push_str(&format!("\n    {reason}"));
        }
        if let Some(why) = d.waits.as_ref().filter(|_| !removed) {
            row.push_str(&format!("\n    waiting for a server: {why}"));
        }
        if let Some(why) = &d.skipped {
            row.push_str(&format!("\n    skipped: {why}"));
        }
        for warning in &d.warnings {
            row.push_str(&format!("\n    warning: {warning}"));
        }
        for line in d.running.iter().flat_map(crate::running::lines) {
            row.push_str(&format!("\n    {line}"));
        }
        if let Some(smoke) = &d.smoke {
            row.push_str(&format!("\n    smoke test: {}", smoke.said()));
            if let Some(token) = smoke.screenshot.as_ref().filter(|_| !removed) {
                row.push_str(&format!(", screenshot at {}{}", d.url.trim_end_matches('/'), token.path()));
            }
        }
        for line in d.disk_writes.iter().flat_map(disk_writes) {
            row.push_str(&format!("\n    {line}"));
        }
        row
    }));
    if list.iter().any(|d| d.production) {
        lines.push("* production".to_owned());
    }
    if list.iter().any(|d| d.rolled_back) {
        lines.push(
            "production was rolled back: new deploys wait until you promote one (`weft promote <project> <id>`)"
                .to_owned(),
        );
    }
    lines.join("\n")
}

/// What `project`'s production was pointed at, and when its server serves it: now, where it says so; and otherwise once
/// it has its build, which it may have to make again (decision 0036).
pub(crate) fn live(project: &str, d: &DeploymentView) -> String {
    let (id, branch, url) = (&d.id, &d.branch, &d.url);
    if d.status == DeploymentStatus::Building {
        return format!(
            "building {branch} again as production's, with production's variables and key: {id}\n  url   {url}\n  \
             {project} serves what it served until that is ready: `weft deployments list {project}` says when"
        );
    }
    let behind: Vec<String> = behind(d).map(moving_over).collect();
    let once = match (behind.as_slice(), &d.switching) {
        ([_, ..], _) => format!("{}: `weft deployments list {project}` says when", behind.join("\n  ")),
        ([], Some(server)) => format!(
            "{server} moves over to it at once if it still has its build, and builds it again first if not: `weft \
             deployments list {project}` says which"
        ),
        ([], None) => return format!("{project} now serves {id} ({branch})\n  url   {url}"),
    };
    format!("{project}'s production is now {id} ({branch})\n  url   {url}\n  {once}")
}

/// Each of production's servers that has no build of `d` yet.
fn behind(d: &DeploymentView) -> impl Iterator<Item = &MovingOverView> {
    d.moving_over.iter().chain(&d.also_moving_over)
}

/// What production's server serves until it has the build of the deployment production points at, and why its last
/// build of it failed (decision 0036). Whether a build runs this minute it does not say, for its server has not.
fn moving_over(over: &MovingOverView) -> String {
    let (server, meanwhile) = (&over.server, over.serves.as_ref());
    match (&over.failed, meanwhile) {
        (Some(why), Some(serves)) => format!(
            "{server} could not build it and tries again; until it can, it goes on serving {serves}\n    why: {why}"
        ),
        (Some(why), None) => format!("{server} could not build it and tries again\n    why: {why}"),
        (None, Some(serves)) => {
            format!("{server} has yet to build it; until it has, it goes on serving {serves}")
        }
        (None, None) => format!("{server} serves it once it has its build"),
    }
}

/// When an idle app freezes, that a frozen one wakes on the next visit (decision 0097), or why its server stopped it
/// (decision 0185).
fn app_note(app: &AppView) -> Option<String> {
    match app.state.as_str() {
        "failed" => app.why.clone(),
        "frozen" => Some("frozen: the next visit wakes it".to_owned()),
        "idle" => {
            let (after, left) = (app.freeze_after_seconds?, app.freezes_in_seconds?);
            let idle = match (after - left.min(after)) / 60 {
                1 => "1 minute".to_owned(),
                n => format!("{n} minutes"),
            };
            let freezes = match left.div_ceil(60) {
                0 => "freezes now".to_owned(),
                1 => "freezes within a minute".to_owned(),
                n => format!("freezes in {n}"),
            };
            Some(format!("idle for {idle}: {freezes} unless someone opens it"))
        }
        _ => None,
    }
}

/// What a deployment's app wrote to its server's disk, and why that matters (decision 0082).
fn disk_writes(writes: &weft_domain::DiskWrites) -> [String; 2] {
    let files = if writes.files == 1 { "1 file".to_owned() } else { format!("{} files", writes.files) };
    let places = match writes.places.split_last() {
        Some((last, [])) => format!(", in {last}"),
        Some((last, others)) => format!(", in {} and {last}", others.join(", ")),
        None => String::new(),
    };
    [
        format!("writes to its server's disk: {files}, {}{places}", bytes(writes.bytes)),
        "lost when it moves or is deployed again, and unseen by its replicas on other servers: keep such files in a \
         database or the team's bucket (`weft blobs`)"
            .to_owned(),
    ]
}

/// A size as a person reads it: `1 byte`, `16 bytes`, `3 KiB`, `12 MiB`, `2 GiB`, rounded up.
pub(crate) fn bytes(size: u64) -> String {
    const KIB: u64 = 1_024;
    match size {
        1 => "1 byte".to_owned(),
        0..KIB => format!("{size} bytes"),
        KIB..0x10_0000 => format!("{} KiB", size.div_ceil(KIB)),
        0x10_0000..0x4000_0000 => format!("{} MiB", size.div_ceil(KIB * KIB)),
        _ => format!("{} GiB", size.div_ceil(KIB * KIB * KIB)),
    }
}

/// Rows under a header, each column as wide as its widest cell, two spaces apart, with nothing trailing.
pub(crate) fn columns(header: &[&str], rows: &[Vec<String>]) -> String {
    let header: Vec<String> = header.iter().map(|&cell| cell.to_owned()).collect();
    let all: Vec<&Vec<String>> = std::iter::once(&header).chain(rows).collect();
    let widths: Vec<usize> = (0..header.len())
        .map(|column| all.iter().map(|row| row.get(column).map_or(0, String::len)).max().unwrap_or(0))
        .collect();
    all.iter()
        .map(|row| {
            let cells = row.iter().zip(&widths).map(|(cell, width)| format!("{cell:<width$}"));
            cells.collect::<Vec<_>>().join("  ").trim_end().to_owned()
        })
        .collect::<Vec<_>>()
        .join("\n")
}

#[cfg(test)]
#[path = "tables_tests.rs"]
mod tests;
