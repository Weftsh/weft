//! A request through a server's router, as a visitor's comes, and what a scenario's failure says of an app that did not
//! answer one: the port the router tried, whether the app's process still runs, and the end of what it printed. A step
//! compares the answer it was given, so all of it is read from the failure itself.

use std::path::Path;
use std::sync::Arc;

use weft_contracts::Upstreams;

pub(crate) async fn answer_from(
    state: Arc<weft_router::RouterState>,
    peer: Option<std::net::SocketAddr>,
    (method, body): (&str, &str),
    host_and_path: &str,
    headers: &[(&str, &str)],
) -> (u16, axum::http::HeaderMap, String) {
    use http_body_util::BodyExt;
    use tower::ServiceExt;

    let (host, path) =
        host_and_path.split_once('/').map_or((host_and_path, "/".to_owned()), |(h, p)| (h, format!("/{p}")));
    let app = weft_router::router(Arc::clone(&state));
    let mut request = axum::http::Request::builder().method(method).uri(path).header("host", host);
    for (name, value) in headers {
        request = request.header(*name, *value);
    }
    let mut request = request.body(axum::body::Body::from(body.to_owned())).unwrap();
    if let Some(peer) = peer {
        request.extensions_mut().insert(axum::extract::ConnectInfo(peer));
    }
    let response = app.oneshot(request).await.unwrap();
    let (status, headers) = (response.status().as_u16(), response.headers().clone());
    let body = response.into_body().collect().await.unwrap().to_bytes();
    let mut said = String::from_utf8_lossy(&body).trim().to_owned();
    if status == 502 && said.starts_with("This app is not answering.") {
        said.push_str(&found(state.data_dir()));
    }
    (status, headers, said)
}

/// What there is to find of the apps on the server whose agent keeps its data in `data`: where the router sends their
/// visitors, and each process its runtime (`ProcessRuntime`, in `<data>/run`) keeps a record of.
fn found(data: &Path) -> String {
    let mut found = String::new();
    let upstreams = std::fs::read(data.join("upstreams.json")).unwrap_or_default();
    match serde_json::from_slice::<Upstreams>(&upstreams) {
        Ok(known) => {
            for (app, addresses) in known.upstreams {
                found.push_str(&format!("\n  the router sends {app} to {}", addresses.join(", ")));
            }
        }
        Err(why) => found.push_str(&format!("\n  upstreams.json cannot be read: {why}")),
    }
    let kept = std::fs::read_dir(data.join("run")).into_iter().flatten().flatten().map(|entry| entry.path());
    let mut records: Vec<_> = kept.filter(|path| path.extension().is_some_and(|e| e == "pid")).collect();
    records.sort();
    if records.is_empty() {
        found.push_str("\n  no app has a process here");
    }
    for record in records {
        let id = record.file_stem().unwrap_or_default().to_string_lossy().into_owned();
        let kept = std::fs::read_to_string(&record).unwrap_or_default();
        let pid = kept.lines().next().unwrap_or_default();
        let running = running(pid);
        let state = if running.is_empty() {
            "has ended".to_owned()
        } else {
            format!("still runs, as {}", running.join(", "))
        };
        let printed = std::fs::read(record.with_file_name(format!("{id}.log"))).unwrap_or_default();
        let printed = String::from_utf8_lossy(&printed);
        let lines: Vec<&str> = printed.lines().collect();
        let end = lines[lines.len().saturating_sub(20)..].join("\n");
        found.push_str(&format!("\n  {id} (pid {pid}) {state}; the end of its output:\n{end}"));
    }
    found
}

/// The name of each process that runs in `group`, an app's: its shell, and what that started. The shell may outlive the
/// app itself, so one word for all of them would hide which is gone. One that ended and that nobody has waited for yet
/// (`Z`) does not run.
fn running(group: &str) -> Vec<String> {
    let all = std::fs::read_dir("/proc").into_iter().flatten().flatten();
    let stats = all.filter_map(|entry| std::fs::read_to_string(entry.path().join("stat")).ok());
    let names = stats.filter_map(|stat| {
        let (name, rest) = stat.split_once('(')?.1.rsplit_once(") ")?;
        let mut fields = rest.split(' ');
        let (state, group_of) = (fields.next()?, fields.nth(1)?);
        (state != "Z" && group_of == group).then(|| name.to_owned())
    });
    names.collect()
}

#[cfg(test)]
mod tests {
    use std::os::unix::process::CommandExt;

    use weft_testkit::TempDir;

    use super::found;

    #[test]
    fn a_failure_says_where_the_router_sent_a_visitor_and_what_became_of_the_app() {
        let data = TempDir::new("features-asking");
        std::fs::create_dir(data.path().join("run")).unwrap();
        let grouped = |program: &str, argument: &str| {
            std::process::Command::new(program).arg(argument).process_group(0).spawn().unwrap()
        };
        let (mut ended, mut worker) = (grouped("true", ""), grouped("sleep", "30"));
        ended.wait().unwrap();
        for (id, pid, printed) in [
            ("prj_1.rev_1.web", ended.id(), "Error: no database\n"),
            ("prj_1.rev_1.worker", worker.id(), "working\n"),
        ] {
            std::fs::write(data.path().join(format!("run/{id}.pid")), format!("{pid}\nabc\n")).unwrap();
            std::fs::write(data.path().join(format!("run/{id}.log")), printed).unwrap();
        }
        let upstreams = r#"{"upstreams":{"prj_1/rev_1":["127.0.0.1:23456"]}}"#;
        std::fs::write(data.path().join("upstreams.json"), upstreams).unwrap();
        let said = found(data.path());
        worker.kill().unwrap();
        worker.wait().unwrap();
        for expected in [
            "the router sends prj_1/rev_1 to 127.0.0.1:23456",
            &format!(
                "prj_1.rev_1.web (pid {}) has ended; the end of its output:\nError: no database",
                ended.id()
            ),
            &format!(
                "prj_1.rev_1.worker (pid {}) still runs, as sleep; the end of its output:\nworking",
                worker.id()
            ),
        ] {
            assert!(said.contains(expected), "{expected:?} is not in:\n{said}");
        }
    }
}
