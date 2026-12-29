use std::io::{BufRead, BufReader, Read, Write};
use std::net::TcpListener;
use std::sync::mpsc::{Receiver, channel};

use serde_json::{Value, json};

use super::{Production, deploy_again};

fn deployment(more: Value) -> Value {
    let mut d = json!({
        "id": "rev_1", "branch": "main", "status": "ready", "production": true, "runs_as_production": true,
        "created_at": 0, "url": "https://shop.test"
    });
    let more: serde_json::Map<String, Value> = serde_json::from_value(more).unwrap();
    d.as_object_mut().unwrap().extend(more);
    d
}

fn serves(project: &str, more: Value) -> Production {
    let d = serde_json::from_value(deployment(more)).unwrap();
    Production::Serves(deploy_again(project, "main", &d).unwrap())
}

/// Production serves a folder's deploy.
pub(crate) fn folders(project: &str) -> Production {
    serves(project, json!({}))
}

/// Production serves its own build of a preview that was promoted.
pub(crate) fn promoted(project: &str) -> Production {
    serves(project, json!({"branch": "feature/login", "commit": "1a2b", "promoted_from": "rev_0"}))
}

/// A control plane that answers each request by the first of `answers` whose start of "GET /path" it has, and any other
/// with 503; and what it was asked.
fn control_plane(answers: Vec<(&'static str, Value)>) -> (String, Receiver<String>) {
    let listener = TcpListener::bind("127.0.0.1:0").unwrap();
    let address = format!("http://{}", listener.local_addr().unwrap());
    let (say, asked) = channel();
    std::thread::spawn(move || {
        for stream in listener.incoming() {
            let mut stream = stream.unwrap();
            let mut reader = BufReader::new(stream.try_clone().unwrap());
            let (mut head, mut length) = (String::new(), 0);
            reader.read_line(&mut head).unwrap();
            loop {
                let mut line = String::new();
                reader.read_line(&mut line).unwrap();
                if line.trim().is_empty() {
                    break;
                }
                let line = line.to_ascii_lowercase();
                if let Some(said) = line.strip_prefix("content-length:") {
                    length = said.trim().parse().unwrap();
                }
            }
            reader.take(length).read_to_end(&mut Vec::new()).unwrap();
            let asked = head.trim().trim_end_matches(" HTTP/1.1").to_owned();
            let answer = answers.iter().find(|(request, _)| *request == asked);
            let (status, body) = match answer {
                Some((_, body)) => ("200 OK", body.clone()),
                None => ("503 Service Unavailable", json!({"code": "unavailable", "message": "not now"})),
            };
            // Before it answers, so that all a command asked is here once the command is over.
            let _ = say.send(asked);
            let body = body.to_string();
            let length = body.len();
            write!(stream, "HTTP/1.1 {status}\r\ncontent-type: application/json\r\ncontent-length: {length}\r\nconnection: close\r\n\r\n{body}").unwrap();
        }
    });
    (address, asked)
}

/// What `weft <command>` prints and exits with, and what it asked.
fn weft(command: &str, answers: Vec<(&'static str, Value)>) -> (i32, String, Vec<String>) {
    let (api, asked) = control_plane(answers);
    let argv = std::iter::once("weft").chain(command.split(' ')).map(str::to_owned);
    let env = |name: &str| match name {
        "WEFT_API_URL" => Some(api.clone()),
        "WEFT_TOKEN" | "VERCEL_TOKEN" => Some("made-up".to_owned()),
        _ => None,
    };
    let open = |_: &str| -> Result<Box<dyn Read + Send>, String> { Err("no links here".to_owned()) };
    let (mut out, mut err) = (Vec::new(), Vec::new());
    let code = crate::run_with(argv, env, &mut std::io::empty(), &mut out, &mut err, &open);
    assert!(err.is_empty(), "{}", String::from_utf8_lossy(&err));
    (code, String::from_utf8(out).unwrap(), asked.try_iter().collect())
}

const SHOW: &str = "GET /v1/projects/shop/app-key";
const ROTATE: &str = "POST /v1/projects/shop/app-key/rotate";
const IMPORT: &str = "POST /v1/import/vercel";
const PROJECT: &str = "GET /v1/projects/shop";
const LIST: &str = "GET /v1/projects/shop/deployments";

/// The three commands that say to deploy again, each with its own request and answer; production holds a refused key.
fn commands() -> [(&'static str, (&'static str, Value)); 3] {
    let key = json!({"project": "shop", "rotations": 1, "production_holds_it": false});
    // The control plane could not read what production serves, so the report's project does not say it.
    let report = json!({"project": project(), "created": false, "variables": ["A"], "domains": [],
        "not_carried_over": []});
    [
        ("app-key show shop", (SHOW, key.clone())),
        ("app-key rotate shop", (ROTATE, json!({"key": key, "redeploys": []}))),
        ("import vercel shop", (IMPORT, report)),
    ]
}

fn project() -> Value {
    json!({"id": "prj_shop", "name": "shop", "repo": "acme/shop", "production_branch": "main",
        "url": "https://shop.test", "created_at": 1})
}

#[test]
fn the_command_named_is_by_what_production_serves() {
    let left = deployment(json!({"id": "rev_0", "production": false, "commit": "9f8e"}));
    let list = json!([left, deployment(json!({}))]);
    for (command, answer) in commands() {
        let (code, out, _) = weft(command, vec![answer, (PROJECT, project()), (LIST, list.clone())]);
        assert_eq!(code, 0, "{command}: {out}");
        assert!(out.contains("`weft deploy shop --folder <folder>`"), "{command}: {out}");
    }
}

#[test]
fn a_failed_read_fails_no_command_and_names_no_deploy() {
    for (command, answer) in commands() {
        for more in [vec![], vec![(PROJECT, project())]] {
            let (code, out, asked) = weft(command, [vec![answer.clone()], more].concat());
            assert_eq!(code, 0, "{command}: {out}");
            assert!(!out.contains("weft deploy"), "{command}: {out}");
            assert!(
                out.to_lowercase().contains("deploy production again") || out.contains("deployed again"),
                "{command}: {out}"
            );
            assert!(asked.len() > 1, "{command} read nothing: {asked:?}");
        }
    }
}

#[test]
fn json_and_a_key_that_is_held_ask_for_nothing_more() {
    for (command, answer) in commands() {
        let (code, _, asked) = weft(&format!("--json {command}"), vec![answer]);
        assert_eq!((code, asked.len()), (0, 1), "{command}: {asked:?}");
    }
    let held = json!({"project": "shop", "rotations": 1, "production_holds_it": true});
    let (code, _, asked) = weft("app-key show shop", vec![(SHOW, held)]);
    assert_eq!((code, asked), (0, vec![SHOW.to_owned()]));
}
