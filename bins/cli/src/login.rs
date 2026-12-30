//! `weft login` (decision 0013): listen on `127.0.0.1`, send the person to the control plane's sign-in
//! page with that port, a random `state` and the challenge of a verifier kept here, and wait for the browser to come
//! back with a code, which is exchanged with the verifier for a token (PKCE): the address the browser keeps in its
//! history holds nothing that works a minute later. Only an answer carrying the same `state` is taken.

use std::io::{BufRead, BufReader, Read, Write};
use std::net::{TcpListener, TcpStream};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, mpsc};
use std::time::Duration;

use weft_contracts::{ApiError, CLI_TOKEN_PATH, CliCodeUse, CliSignedIn, ErrorCode};
use weft_reach::Trust;

use crate::client::Client;
use crate::done::LoggedIn;

/// How long the browser has to come back.
const WAIT: Duration = Duration::from_secs(600);
/// How long a connection has to say its next line, and the most it may say. The browser says all of it at once, with
/// every cookie any program served at 127.0.0.1 ever gave it.
const PATIENCE: Duration = Duration::from_secs(10);
const LARGEST_REQUEST: u64 = 256 * 1024;

#[derive(PartialEq, Eq)]
enum Answer {
    /// To be exchanged for a token.
    Code { login: String, code: String },
    /// From a control plane before December 2026, which knows no code.
    Token { login: String, token: String, expires_at: Option<u64>, days: Option<u64> },
    /// On no team: `why`, when the control plane said (an account too new for a team of its own, decision 0088).
    NotAMember { login: String, why: Option<String> },
}

/// Everything but the code and the token.
impl std::fmt::Debug for Answer {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::Code { login, .. } => f.debug_struct("Code").field("login", login).finish_non_exhaustive(),
            Self::Token { login, expires_at, days, .. } => f
                .debug_struct("Token")
                .field("login", login)
                .field("expires_at", expires_at)
                .field("days", days)
                .finish_non_exhaustive(),
            Self::NotAMember { login, why } => {
                f.debug_struct("NotAMember").field("login", login).field("why", why).finish()
            }
        }
    }
}

/// `N` random bytes in hex.
fn random<const N: usize>() -> Result<String, ApiError> {
    let mut bytes = [0u8; N];
    getrandom::fill(&mut bytes)
        .map_err(|e| ApiError::new(ErrorCode::Internal, format!("no randomness: {e}")))?;
    Ok(bytes.iter().map(|b| format!("{b:02x}")).collect())
}

/// Who signed in, their token, and when it stops (absent from a control plane before decision 0066).
pub(crate) struct Signed {
    pub login: String,
    pub token: String,
    pub expires_at: Option<u64>,
    pub days: Option<u64>,
}

/// What `weft login` says once the token is kept: for how many days it works, when the control plane says. Its
/// count, not this machine's clock against its moment, which a laptop's drift would make wrong.
pub(crate) fn signed_in(signed: &LoggedIn) -> String {
    let LoggedIn { login, kept_in, days, .. } = signed;
    match days {
        Some(days) => format!(
            "Signed in as {login}. Your token is kept in {kept_in}; it works for {days} days, then run `weft login` again."
        ),
        None => format!("Signed in as {login}. Your token is kept in {kept_in}."),
    }
}

/// Signs in through the browser; returns who signed in, the token, and when it stops. The control plane at `api` is
/// known by `trust`.
pub(crate) fn login(
    api: &str,
    trust: Trust,
    open_browser: bool,
    out: &mut dyn Write,
) -> Result<Signed, ApiError> {
    let failed =
        |e: std::io::Error| ApiError::new(ErrorCode::Internal, format!("cannot listen for the browser: {e}"));
    let listener = TcpListener::bind("127.0.0.1:0").map_err(failed)?;
    let port = listener.local_addr().map_err(failed)?.port();
    let (state, verifier) = (random::<16>()?, random::<32>()?);
    let challenge = weft_adapter_crypto::pkce_challenge(&verifier);
    let page = api.trim_end_matches('/');
    let url = format!("{page}/v1/auth/cli?port={port}&state={state}&challenge={challenge}");
    let _ = writeln!(out, "Sign in with GitHub at:\n  {url}");
    let _ = out.flush();
    if open_browser {
        open(&url);
    }
    match listen(listener, state).recv_timeout(WAIT) {
        Ok(Answer::Code { code, .. }) => exchange(api, trust, code, verifier),
        Ok(Answer::Token { login, token, expires_at, days }) => Ok(Signed { login, token, expires_at, days }),
        Ok(Answer::NotAMember { why: Some(why), .. }) => Err(ApiError::new(ErrorCode::Forbidden, why)),
        Ok(Answer::NotAMember { login, why: None }) => Err(ApiError::new(
            ErrorCode::Unauthorized,
            format!(
                "{login} is not a member of this team: a member can add them with `weft members add {login}`"
            ),
        )),
        Err(_) => Err(ApiError::new(
            ErrorCode::Unavailable,
            "the browser did not come back in time: run `weft login` again",
        )),
    }
}

/// The token for the code the browser brought back, asked of the control plane itself, with the verifier only this
/// command has.
fn exchange(api: &str, trust: Trust, code: String, verifier: String) -> Result<Signed, ApiError> {
    let CliSignedIn { login, token, expires_at, days } =
        Client::new(api, "", trust).post_signed_out(CLI_TOKEN_PATH, &CliCodeUse { code, verifier })?;
    Ok(Signed { login, token, expires_at: Some(expires_at), days: Some(days) })
}

/// What the browser brings back to `listener`, once it carries `state`. Each connection is heard on a thread of its own:
/// a browser may open one it never uses, and anyone on this machine may, and neither holds up the one that answers.
fn listen(listener: TcpListener, state: String) -> mpsc::Receiver<Answer> {
    let (sender, receiver) = mpsc::channel();
    let (state, heard) = (Arc::<str>::from(state), Arc::new(AtomicBool::new(false)));
    let at = listener.local_addr().ok();
    std::thread::spawn(move || {
        for stream in listener.incoming().flatten() {
            if heard.load(Ordering::SeqCst) {
                return;
            }
            let (sender, state, heard) = (sender.clone(), Arc::clone(&state), Arc::clone(&heard));
            std::thread::spawn(move || {
                let Some(answer) = answer(stream, &state) else { return };
                let _ = sender.send(answer);
                heard.store(true, Ordering::SeqCst);
                // One more connection, for the loop to see it is done and let its port go.
                let _ = at.map(TcpStream::connect);
            });
        }
    });
    receiver
}

/// Reads one request; answers the browser, and returns what it carried if it is the callback for `state`.
fn answer(stream: TcpStream, state: &str) -> Option<Answer> {
    stream.set_read_timeout(Some(PATIENCE)).ok()?;
    let mut reader = BufReader::new(stream.try_clone().ok()?.take(LARGEST_REQUEST));
    let mut request_line = String::new();
    reader.read_line(&mut request_line).ok()?;
    let mut line = String::new();
    while reader.read_line(&mut line).ok()? > 2 {
        line.clear();
    }
    let target = request_line.split_whitespace().nth(1).unwrap_or_default();
    let found =
        target.strip_prefix("/callback?").map(parse).filter(|fields| field(fields, "state") == Some(state));
    let (status, page, answer) = match found {
        None => ("404 Not Found", "Nothing here.".to_owned(), None),
        Some(fields) => {
            let login = field(&fields, "login").unwrap_or_default().to_owned();
            let signed_in =
                format!("Signed in as {login}. You can close this tab and go back to the terminal.");
            match (field(&fields, "code"), field(&fields, "token")) {
                (Some(code), _) => ("200 OK", signed_in, Some(Answer::Code { login, code: code.to_owned() })),
                (None, Some(token)) => (
                    "200 OK",
                    signed_in,
                    Some(Answer::Token {
                        login,
                        token: token.to_owned(),
                        expires_at: field(&fields, "expires_at").and_then(|at| at.parse().ok()),
                        days: field(&fields, "days").and_then(|days| days.parse().ok()),
                    }),
                ),
                (None, None) => {
                    let why = field(&fields, "why").map(str::to_owned);
                    let page = why.clone().unwrap_or_else(|| format!(
                        "Signed in to GitHub as {login}, who is not a member of this team: a member can add them with weft members add {login}."
                    ));
                    ("200 OK", page, Some(Answer::NotAMember { login, why }))
                }
            }
        }
    };
    let body = format!(
        "<!doctype html><meta charset=\"utf-8\"><title>weft login</title><p>{}</p>",
        page.replace('<', "&lt;")
    );
    let mut stream = stream;
    let _ = write!(
        stream,
        "HTTP/1.1 {status}\r\ncontent-type: text/html; charset=utf-8\r\ncontent-length: {}\r\nconnection: close\r\n\r\n{body}",
        body.len()
    );
    answer
}

fn parse(query: &str) -> Vec<(String, String)> {
    query.split('&').filter_map(|pair| pair.split_once('=')).map(|(k, v)| (k.to_owned(), decode(v))).collect()
}

fn field<'a>(fields: &'a [(String, String)], name: &str) -> Option<&'a str> {
    fields.iter().find(|(k, _)| k == name).map(|(_, v)| v.as_str())
}

fn decode(text: &str) -> String {
    let bytes = text.as_bytes();
    let mut out = Vec::with_capacity(bytes.len());
    let mut i = 0;
    while let Some(&byte) = bytes.get(i) {
        let hex = bytes
            .get(i + 1..i + 3)
            .and_then(|h| std::str::from_utf8(h).ok())
            .and_then(|h| u8::from_str_radix(h, 16).ok());
        match (byte, hex) {
            (b'%', Some(value)) => {
                out.push(value);
                i += 3;
            }
            (b'+', _) => {
                out.push(b' ');
                i += 1;
            }
            _ => {
                out.push(byte);
                i += 1;
            }
        }
    }
    String::from_utf8_lossy(&out).into_owned()
}

/// Opens `url` in the person's browser, if one can be found; the address is printed either way.
fn open(url: &str) {
    let tried = if cfg!(target_os = "macos") {
        std::process::Command::new("open").arg(url).spawn()
    } else if cfg!(windows) {
        std::process::Command::new("cmd").args(["/C", "start", "", url]).spawn()
    } else {
        std::process::Command::new("xdg-open").arg(url).spawn()
    };
    drop(tried);
}

#[cfg(test)]
#[path = "login_code_tests.rs"]
pub(crate) mod code_tests;

#[cfg(test)]
mod tests {
    use weft_testkit::time_that_ran::Limit;

    use super::*;

    fn send(port: u16, path: &str) -> String {
        let mut stream = TcpStream::connect(("127.0.0.1", port)).unwrap();
        write!(stream, "GET {path} HTTP/1.1\r\nhost: 127.0.0.1\r\n\r\n").unwrap();
        let mut reply = String::new();
        std::io::Read::read_to_string(&mut stream, &mut reply).unwrap();
        reply
    }

    #[test]
    fn takes_only_the_answer_carrying_its_own_state() {
        let listener = TcpListener::bind("127.0.0.1:0").unwrap();
        let port = listener.local_addr().unwrap().port();
        let handle = std::thread::spawn(move || {
            listener.incoming().flatten().find_map(|stream| answer(stream, "the-state"))
        });
        assert!(send(port, "/callback?state=another&token=stolen&login=x").starts_with("HTTP/1.1 404"));
        let page = send(
            port,
            "/callback?state=the-state&login=octocat&token=wbt_abc%2Bdef&expires_at=7776001000&days=90",
        );
        assert!(page.contains("Signed in as octocat"), "{page}");
        let answer = handle.join().unwrap();
        let (expires_at, days) = (Some(7_776_001_000), Some(90));
        let (login, token) = ("octocat".to_owned(), "wbt_abc+def".to_owned());
        assert_eq!(answer, Some(Answer::Token { login, token, expires_at, days }));
    }

    /// A browser may open a connection it sends nothing on, and so may anyone else on this machine.
    #[test]
    fn hears_the_browser_past_a_connection_that_says_nothing() {
        let listener = TcpListener::bind("127.0.0.1:0").unwrap();
        let port = listener.local_addr().unwrap().port();
        let answers = listen(listener, "the-state".to_owned());
        let mut idle = TcpStream::connect(("127.0.0.1", port)).unwrap();
        write!(idle, "GET /callback").unwrap();
        let browser =
            std::thread::spawn(move || send(port, "/callback?state=the-state&login=octocat&token=wbt_1"));
        let answer = Limit::of(Duration::from_secs(5)).recv(&answers).expect("the browser was heard");
        assert!(matches!(answer, Answer::Token { login, .. } if login == "octocat"));
        assert!(browser.join().unwrap().contains("Signed in as octocat"));
        drop(idle);
    }

    #[test]
    fn shows_why_someone_on_no_team_was_given_no_token() {
        let listener = TcpListener::bind("127.0.0.1:0").unwrap();
        let port = listener.local_addr().unwrap().port();
        let handle = std::thread::spawn(move || {
            listener.incoming().flatten().find_map(|stream| answer(stream, "the-state"))
        });
        let page = send(
            port,
            "/callback?state=the-state&login=monalisa&error=not_a_member&why=too+new%3A+in+27+days.",
        );
        assert!(page.contains("too new: in 27 days."), "{page}");
        let why = Some("too new: in 27 days.".to_owned());
        assert_eq!(handle.join().unwrap(), Some(Answer::NotAMember { login: "monalisa".to_owned(), why }));
    }
}
