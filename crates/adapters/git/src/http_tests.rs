//! The adapter against a private repository served over HTTP by git's own `git http-backend`, behind a check of
//! the `Authorization` header as GitHub makes it: it reads the repository only with the token, never leaves the
//! token where the build can read it, and never sends it to a host a redirect names.

use std::io::{BufRead, BufReader, Read, Write};
use std::net::{TcpListener, TcpStream};
use std::path::{Path, PathBuf};
use std::process::Stdio;
use std::sync::{Arc, Mutex};

use base64::Engine;
use base64::engine::general_purpose::STANDARD;
use weft_domain::{RepoRef, RepoToken, Timestamp};
use weft_ports::{Source, SourceError};
use weft_testkit::{TempDir, time_that_ran::Limit, told_when_stopped};

use super::tests::upstream;
use super::{GitSource, without};

const TOKEN: &str = "ghs_reads-acme-shop-alone";

/// Every `Authorization` header a server was sent, `None` for a request without one.
type Seen = Arc<Mutex<Vec<Option<String>>>>;

/// What the server does with each request.
#[derive(Clone)]
enum Serve {
    /// Hands it to `git http-backend` over the repositories in this folder, if it carries the token.
    Git(PathBuf),
    /// Sends it on to another address, as a moved repository or a hostile host might.
    Redirect(String),
    /// Names the commits there are, says back the `Authorization` it was sent when it is asked for one, and then nothing
    /// more, with the connection open.
    Stuck(PathBuf),
}

/// A request as read: its line, its headers (lowercased names) and its body.
type Request = (String, Vec<(String, String)>, Vec<u8>);

/// One request off the connection.
fn read_request(stream: &mut TcpStream) -> Option<Request> {
    let mut reader = BufReader::new(stream.try_clone().ok()?);
    let mut line = String::new();
    reader.read_line(&mut line).ok()?;
    let mut headers = Vec::new();
    loop {
        let mut header = String::new();
        reader.read_line(&mut header).ok()?;
        let header = header.trim_end();
        if header.is_empty() {
            break;
        }
        let (name, value) = header.split_once(':')?;
        headers.push((name.trim().to_ascii_lowercase(), value.trim().to_owned()));
    }
    let length =
        headers.iter().find(|(n, _)| n == "content-length").map_or(0, |(_, v)| v.parse().unwrap_or(0));
    let mut body = vec![0; length];
    reader.read_exact(&mut body).ok()?;
    Some((line.trim_end().to_owned(), headers, body))
}

/// The request run through `git http-backend` as CGI, and its answer as HTTP.
fn backend(root: &Path, line: &str, headers: &[(String, String)], body: &[u8]) -> Vec<u8> {
    let header =
        |name: &str| headers.iter().find(|(n, _)| n == name).map(|(_, v)| v.clone()).unwrap_or_default();
    let mut parts = line.split(' ');
    let (method, target) = (parts.next().unwrap_or("GET"), parts.next().unwrap_or("/"));
    let (path, query) = target.split_once('?').unwrap_or((target, ""));
    let mut child = weft_testkit::git(root)
        .arg("http-backend")
        .env("GIT_PROJECT_ROOT", root)
        .env("GIT_HTTP_EXPORT_ALL", "1")
        .env("REQUEST_METHOD", method)
        .env("PATH_INFO", path)
        .env("QUERY_STRING", query)
        .env("CONTENT_TYPE", header("content-type"))
        .env("CONTENT_LENGTH", body.len().to_string())
        .env("HTTP_GIT_PROTOCOL", header("git-protocol"))
        .env("REMOTE_ADDR", "127.0.0.1")
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .spawn()
        .unwrap();
    child.stdin.take().unwrap().write_all(body).unwrap();
    let out = child.wait_with_output().unwrap().stdout;
    let split = out.windows(4).position(|w| w == b"\r\n\r\n").map(|i| (i, 4));
    let split = split.or_else(|| out.windows(2).position(|w| w == b"\n\n").map(|i| (i, 2)));
    let (end, gap) = split.unwrap();
    let cgi = String::from_utf8_lossy(&out[..end]).into_owned();
    let content = &out[end + gap..];
    let status = cgi.lines().find_map(|l| l.strip_prefix("Status: ")).unwrap_or("200 OK").to_owned();
    let kept: String =
        cgi.lines().filter(|l| !l.starts_with("Status:")).map(|l| format!("{l}\r\n")).collect();
    let mut answer =
        format!("HTTP/1.1 {status}\r\n{kept}Content-Length: {}\r\nConnection: close\r\n\r\n", content.len())
            .into_bytes();
    answer.extend_from_slice(content);
    answer
}

/// What a host says as it is asked for a commit, as git's protocol carries it to whoever waits: no commit it starts
/// from, nothing in common, and a line for a person.
fn says_and_stops(line: &str) -> Vec<u8> {
    let line = format!("\u{2}{line}\n");
    let said = format!("00000008NAK\n{:04x}{line}", line.len() + 4);
    format!("HTTP/1.1 200 OK\r\nContent-Type: application/x-git-upload-pack-result\r\n\r\n{said}")
        .into_bytes()
}

/// A server on a port of its own, and every `Authorization` header it was sent.
fn server(serve: Serve) -> (String, Seen) {
    let listener = TcpListener::bind("127.0.0.1:0").unwrap();
    let base = format!("http://{}", listener.local_addr().unwrap());
    let seen = Seen::default();
    let record = seen.clone();
    let expected = format!("Basic {}", STANDARD.encode(format!("x-access-token:{TOKEN}")));
    std::thread::spawn(move || {
        let mut held = Vec::new();
        for stream in listener.incoming() {
            let Ok(mut stream) = stream else { continue };
            let Some((line, headers, body)) = read_request(&mut stream) else { continue };
            let auth = headers.iter().find(|(n, _)| n == "authorization").map(|(_, v)| v.clone());
            record.lock().unwrap().push(auth.clone());
            let answer = match &serve {
                Serve::Redirect(to) => {
                    let target = line.split(' ').nth(1).unwrap_or("/");
                    format!("HTTP/1.1 302 Found\r\nLocation: {to}{target}\r\nContent-Length: 0\r\nConnection: close\r\n\r\n")
                        .into_bytes()
                }
                Serve::Stuck(_) if body.ends_with(b"done\n") => {
                    held.extend(stream.try_clone());
                    says_and_stops(&format!("counting objects for {}", auth.unwrap_or_default()))
                }
                Serve::Stuck(root) => {
                    // The protocol's first version, whose answer `says_and_stops` gives.
                    let first: Vec<_> = headers.into_iter().filter(|(n, _)| n != "git-protocol").collect();
                    backend(root, &line, &first, &body)
                }
                Serve::Git(root) if auth.as_deref() == Some(expected.as_str()) => {
                    backend(root, &line, &headers, &body)
                }
                // GitHub answers a private repository it will not show as if it were not there.
                Serve::Git(_) => {
                    b"HTTP/1.1 404 Not Found\r\nContent-Length: 0\r\nConnection: close\r\n\r\n".to_vec()
                }
            };
            let _ = stream.write_all(&answer);
        }
    });
    (base, seen)
}

fn shop() -> RepoRef {
    RepoRef::parse("acme/shop").unwrap()
}

fn token(secret: &str) -> RepoToken {
    RepoToken::new(secret, Timestamp::from_millis(0))
}

/// Every file under `dir`, read as bytes, that holds `needle`.
fn files_holding(dir: &Path, needle: &str) -> Vec<PathBuf> {
    let mut found = Vec::new();
    for entry in std::fs::read_dir(dir).unwrap().flatten() {
        let path = entry.path();
        if path.is_dir() {
            found.extend(files_holding(&path, needle));
        } else if std::fs::read(&path).unwrap().windows(needle.len()).any(|w| w == needle.as_bytes()) {
            found.push(path);
        }
    }
    found
}

#[test]
fn reads_a_private_repository_with_its_token_and_not_without() {
    let dir = TempDir::new("git-private");
    let sha = upstream(dir.path());
    let (base, seen) = server(Serve::Git(dir.path().to_path_buf()));
    let source = GitSource::new(&base);
    let without = source.fetch(&shop(), "main", None, None, &dir.path().join("a"));
    assert!(matches!(without, Err(SourceError::NotFound(_) | SourceError::Failed(_))), "{without:?}");
    let wrong = source.fetch(
        &shop(),
        "main",
        None,
        Some(&token("ghs_for-another-repository")),
        &dir.path().join("b"),
    );
    assert!(wrong.is_err(), "{wrong:?}");
    let tip = source.fetch(&shop(), "main", None, Some(&token(TOKEN)), &dir.path().join("c"));
    assert_eq!(tip.unwrap().commit, sha);
    let exact = source.fetch(&shop(), "main", Some(&sha), Some(&token(TOKEN)), &dir.path().join("d"));
    assert_eq!(exact.unwrap().commit, sha);
    assert!(seen.lock().unwrap().iter().any(Option::is_none), "the anonymous try reached the server");
}

#[test]
fn never_leaves_the_token_where_the_build_can_read_it() {
    let dir = TempDir::new("git-private-leak");
    upstream(dir.path());
    let (base, _) = server(Serve::Git(dir.path().to_path_buf()));
    let into = dir.path().join("checkout");
    GitSource::new(&base).fetch(&shop(), "main", None, Some(&token(TOKEN)), &into).unwrap();
    let basic = STANDARD.encode(format!("x-access-token:{TOKEN}"));
    for needle in [TOKEN, basic.as_str(), "extraheader"] {
        assert_eq!(
            files_holding(&into, needle),
            Vec::<PathBuf>::new(),
            "{needle} was written into the checkout"
        );
    }
}

#[test]
fn sends_the_token_to_no_host_a_redirect_names() {
    let dir = TempDir::new("git-private-redirect");
    upstream(dir.path());
    let (elsewhere, heard_elsewhere) = server(Serve::Git(dir.path().to_path_buf()));
    let (base, _) = server(Serve::Redirect(elsewhere));
    let fetched =
        GitSource::new(&base).fetch(&shop(), "main", None, Some(&token(TOKEN)), &dir.path().join("a"));
    assert!(fetched.is_err(), "{fetched:?}");
    let leaked = heard_elsewhere
        .lock()
        .unwrap()
        .iter()
        .flatten()
        .any(|auth| auth.contains(&STANDARD.encode(format!("x-access-token:{TOKEN}"))));
    assert!(!leaked, "the token went to the host the redirect named");
}

/// A host that takes the connection and never says a word, as a partition or a hostile one does.
#[test]
fn stops_git_when_its_host_never_answers() {
    let listener = TcpListener::bind("127.0.0.1:0").unwrap();
    let base = format!("http://{}", listener.local_addr().unwrap());
    std::thread::spawn(move || {
        let held: Vec<_> = listener.incoming().collect();
        drop(held);
    });
    let dir = TempDir::new("git-silent");
    told_when_stopped(
        |within| {
            let source = GitSource { within, ..GitSource::new(&base) };
            let (done, said) = std::sync::mpsc::channel();
            let into = dir.path().join(format!("{within:?}"));
            std::thread::spawn(move || done.send(source.fetch(&shop(), "main", None, None, &into)).unwrap());
            let fetched = Limit::of(within + std::time::Duration::from_secs(20)).recv(&said);
            let Err(SourceError::Failed(why)) = fetched.expect("git is still waiting") else {
                panic!("it fetched from a host that says nothing");
            };
            why
        },
        |limit| format!("git had not ended after {limit}, and was stopped"),
    );
}

/// Long before its time is up, git gives up by itself on a host that sends nothing.
#[test]
fn gives_up_on_a_silent_host_before_its_time_is_up() {
    // It takes each connection, and says nothing on it.
    let silent = TcpListener::bind("127.0.0.1:0").unwrap();
    let base = format!("http://{}", silent.local_addr().unwrap());
    let dir = TempDir::new("git-silence");
    let (within, silence) = (std::time::Duration::from_secs(60), std::time::Duration::from_secs(1));
    let source = GitSource { within, silence, ..GitSource::new(base) };
    let fetched = source.fetch(&shop(), "main", None, None, &dir.path().join("checkout"));
    let Err(SourceError::Failed(why)) = fetched else { panic!("{fetched:?}") };
    assert!(why.contains("Operation too slow") && !why.contains("was stopped"), "{why}");
}

/// What a host said before it went quiet says why the deploy failed, and a host can say back what it was sent.
#[test]
fn says_what_git_had_said_when_its_time_ran_out_and_never_the_token() {
    let dir = TempDir::new("git-stuck");
    upstream(dir.path());
    let (base, seen) = server(Serve::Stuck(dir.path().to_path_buf()));
    let basic = STANDARD.encode(format!("x-access-token:{TOKEN}"));
    told_when_stopped(
        |within| {
            let source = GitSource { within, ..GitSource::new(&base) };
            let into = dir.path().join(format!("{within:?}"));
            let fetched = source.fetch(&shop(), "main", None, Some(&token(TOKEN)), &into);
            let Err(SourceError::Failed(why)) = fetched else { panic!("{fetched:?}") };
            assert!(!why.contains(&basic) && !why.contains(TOKEN), "{why}");
            why.lines().map(|line| line.trim_end().to_owned()).collect::<Vec<_>>()
        },
        |limit| {
            let stopped = format!("git had not ended after {limit}, and was stopped");
            let said = "remote: counting objects for Basic [redacted]".to_owned();
            vec![stopped.clone(), "git said:".to_owned(), said, stopped]
        },
    );
    assert!(seen.lock().unwrap().iter().flatten().any(|auth| auth.ends_with(&basic)), "the host had it");
}

/// Git is stopped at any moment, in the middle of a word too, and puts spaces after each line of its host's.
#[test]
fn takes_a_token_out_of_what_git_said_also_where_it_was_cut() {
    let basic = STANDARD.encode(format!("x-access-token:{TOKEN}"));
    for (said, shown) in [
        (format!("sent {TOKEN}, then {basic}."), "sent [redacted], then [redacted]."),
        (format!("sent {}\nstopped", &TOKEN[..TOKEN.len() - 1]), "sent [redacted]\nstopped"),
        (format!("sent {}", &basic[..basic.len() / 2]), "sent [redacted]"),
        (format!("sent {}        \nstopped", &TOKEN[..9]), "sent [redacted]        \nstopped"),
        (format!("sent {}        \rstopped", &basic[..30]), "sent [redacted]        \rstopped"),
        ("remote: counting".to_owned(), "remote: counting"),
    ] {
        assert_eq!(without(&token(TOKEN), &said), shown);
    }
}

#[test]
fn keeps_no_more_of_what_git_prints_than_its_most() {
    let dir = TempDir::new("git-long-message");
    upstream(dir.path());
    let work = dir.path().join("work");
    let run = |args: &[&str]| {
        assert!(weft_testkit::git(&work).args(args).status().unwrap().success());
    };
    let message = dir.path().join("message");
    std::fs::write(&message, "long ".repeat(500_000)).unwrap();
    run(&["config", "user.name", "t"]);
    run(&["config", "user.email", "t@example.com"]);
    run(&["commit", "--quiet", "--allow-empty", "-F", message.to_str().unwrap()]);
    run(&["push", "--quiet", "../acme/shop.git", "main"]);
    let source = GitSource::new(format!("file://{}", dir.path().display()));
    let shop = RepoRef::parse("acme/shop").unwrap();
    let fetched = source.fetch(&shop, "main", None, None, &dir.path().join("checkout")).unwrap();
    assert_eq!(fetched.note, None, "a message past the most is left out, not cut into something else");
}
