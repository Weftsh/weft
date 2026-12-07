//! A mail server on this machine for the tests: TLS from the start, STARTTLS, or (to be refused) neither; AUTH PLAIN
//! and LOGIN against one user and password; each mail it takes read back into its address, subject and text.

use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex, PoisonError};

use base64::Engine;
use base64::engine::general_purpose::STANDARD;
use rcgen::{BasicConstraints, CertificateParams, CertifiedIssuer, DnType, IsCa, KeyPair};
use rustls::ServerConfig;
use rustls::pki_types::pem::PemObject;
use rustls::pki_types::{CertificateDer, PrivateKeyDer};
use tokio::io::{AsyncBufReadExt, AsyncRead, AsyncWrite, AsyncWriteExt, BufReader};
use tokio::net::{TcpListener, TcpStream};
use tokio::task::JoinHandle;
use tokio_rustls::TlsAcceptor;
use weft_domain::{EmailAddress, Mail};

/// The one user the stand-in takes, and its password: with an `@`, a `:`, a `/` and a `%`, which a URL must encode.
pub(crate) const USER: &str = "weft";
pub(crate) const PASSWORD: &str = "p@ss:w/rd% stand-in";

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum Security {
    /// TLS from the first byte, as on port 465.
    Implicit,
    /// Plain until the client asks for STARTTLS, as on port 587.
    StartTls,
    /// Plain throughout, offering no STARTTLS: what a client must refuse to send through.
    Clear,
}

/// The server, until it is dropped: where it listens, the authority that signed its certificate, and what it took.
pub(crate) struct StandIn {
    pub(crate) port: u16,
    pub(crate) authority_pem: String,
    mails: Arc<Mutex<Vec<Mail>>>,
    refuse_next: Arc<AtomicBool>,
    serving: JoinHandle<()>,
}

impl Drop for StandIn {
    fn drop(&mut self) {
        self.serving.abort();
    }
}

impl weft_testkit::mailer::Inbox for StandIn {
    fn delivered(&self) -> Vec<Mail> {
        self.mails.lock().unwrap_or_else(PoisonError::into_inner).clone()
    }

    fn refuse_next(&self) {
        self.refuse_next.store(true, Ordering::SeqCst);
    }
}

#[derive(Clone)]
struct Shared {
    security: Security,
    acceptor: TlsAcceptor,
    mails: Arc<Mutex<Vec<Mail>>>,
    refuse_next: Arc<AtomicBool>,
}

impl StandIn {
    pub(crate) async fn start(security: Security) -> Self {
        let mut params = CertificateParams::new(Vec::<String>::new()).unwrap();
        params.is_ca = IsCa::Ca(BasicConstraints::Unconstrained);
        params.distinguished_name.push(DnType::CommonName, "Weft mail test authority");
        let authority = CertifiedIssuer::self_signed(params, KeyPair::generate().unwrap()).unwrap();
        let key = KeyPair::generate().unwrap();
        let leaf = CertificateParams::new(vec!["127.0.0.1".to_owned()])
            .unwrap()
            .signed_by(&key, &authority)
            .unwrap();
        let chain: Vec<CertificateDer<'static>> =
            CertificateDer::pem_slice_iter(leaf.pem().as_bytes()).collect::<Result<_, _>>().unwrap();
        let config = ServerConfig::builder_with_provider(Arc::new(rustls::crypto::ring::default_provider()))
            .with_safe_default_protocol_versions()
            .unwrap()
            .with_no_client_auth()
            .with_single_cert(chain, PrivateKeyDer::from_pem_slice(key.serialize_pem().as_bytes()).unwrap())
            .unwrap();
        let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
        let port = listener.local_addr().unwrap().port();
        let shared = Shared {
            security,
            acceptor: TlsAcceptor::from(Arc::new(config)),
            mails: Arc::default(),
            refuse_next: Arc::default(),
        };
        let (mails, refuse_next) = (Arc::clone(&shared.mails), Arc::clone(&shared.refuse_next));
        let serving = tokio::spawn(async move {
            while let Ok((stream, _)) = listener.accept().await {
                tokio::spawn(connection(stream, shared.clone()));
            }
        });
        Self { port, authority_pem: authority.pem(), mails, refuse_next, serving }
    }
}

async fn connection(stream: TcpStream, shared: Shared) {
    match shared.security {
        Security::Implicit => {
            if let Ok(tls) = shared.acceptor.accept(stream).await {
                converse(tls, &shared, true, true).await;
            }
        }
        Security::StartTls | Security::Clear => {
            if let Some(plain) = converse(stream, &shared, true, false).await
                && let Ok(tls) = shared.acceptor.accept(plain).await
            {
                converse(tls, &shared, false, true).await;
            }
        }
    }
}

/// What to do with a command: say something, or more than that.
enum Next {
    Say(String),
    Upgrade,
    Auth(String),
    Data,
    Quit,
}

/// Where one conversation stands.
struct Session<'a> {
    shared: &'a Shared,
    secure: bool,
    authed: bool,
    recipients: Vec<String>,
}

impl Session<'_> {
    fn offers_starttls(&self) -> bool {
        self.shared.security == Security::StartTls && !self.secure
    }

    fn answer(&mut self, line: &str) -> Next {
        let upper = line.to_ascii_uppercase();
        match upper.split([' ', ':']).next().unwrap_or_default() {
            "EHLO" => Next::Say(self.ehlo()),
            "STARTTLS" if self.offers_starttls() => Next::Upgrade,
            "AUTH" if self.secure => Next::Auth(line.get(5..).unwrap_or_default().to_owned()),
            "MAIL" => {
                self.recipients.clear();
                Next::Say(
                    if self.authed { "250 2.1.0 ok" } else { "530 5.7.0 authenticate first" }.to_owned(),
                )
            }
            "RCPT" => Next::Say(self.recipient(line)),
            "DATA" if !self.recipients.is_empty() => Next::Data,
            "RSET" | "NOOP" => {
                self.recipients.clear();
                Next::Say("250 2.0.0 ok".to_owned())
            }
            "QUIT" => Next::Quit,
            _ => Next::Say("502 5.5.1 not here".to_owned()),
        }
    }

    fn ehlo(&self) -> String {
        let mut lines = vec!["250-stand-in"];
        lines.extend(self.offers_starttls().then_some("250-STARTTLS"));
        lines.extend(self.secure.then_some("250-AUTH PLAIN LOGIN"));
        lines.push("250 8BITMIME");
        lines.join("\r\n")
    }

    fn recipient(&mut self, line: &str) -> String {
        if self.shared.refuse_next.swap(false, Ordering::SeqCst) {
            return "550 5.1.1 no such mailbox here".to_owned();
        }
        self.recipients.push(between_brackets(line));
        "250 2.1.5 ok".to_owned()
    }

    fn take(&mut self, message: &str) {
        let mails = self.recipients.drain(..).map(|to| read_mail(&to, message));
        self.shared.mails.lock().unwrap_or_else(PoisonError::into_inner).extend(mails);
    }
}

/// One SMTP conversation on `stream`; the stream back when the client asked for STARTTLS and was told to go ahead.
async fn converse<S: AsyncRead + AsyncWrite + Unpin>(
    stream: S,
    shared: &Shared,
    greet: bool,
    secure: bool,
) -> Option<S> {
    let mut io = BufReader::new(stream);
    if greet {
        say(&mut io, "220 stand-in ESMTP").await?;
    }
    let mut session = Session { shared, secure, authed: false, recipients: Vec::new() };
    loop {
        let line = read_line(&mut io).await?;
        match session.answer(&line) {
            Next::Say(text) => say(&mut io, &text).await?,
            Next::Upgrade => {
                say(&mut io, "220 2.0.0 go ahead").await?;
                return Some(io.into_inner());
            }
            Next::Auth(how) => {
                session.authed = authenticate(&mut io, &how).await?;
                say(
                    &mut io,
                    if session.authed { "235 2.7.0 welcome" } else { "535 5.7.8 not those credentials" },
                )
                .await?;
            }
            Next::Data => {
                say(&mut io, "354 end with a line holding only a full stop").await?;
                session.take(&read_data(&mut io).await?);
                say(&mut io, "250 2.0.0 taken").await?;
            }
            Next::Quit => {
                say(&mut io, "221 2.0.0 bye").await?;
                return None;
            }
        }
    }
}

/// AUTH PLAIN (its response given with the command, or asked for) or AUTH LOGIN: whether it named the one user and
/// password taken here.
async fn authenticate<S: AsyncRead + AsyncWrite + Unpin>(io: &mut BufReader<S>, how: &str) -> Option<bool> {
    let (mechanism, given) = how.split_once(' ').unwrap_or((how, ""));
    if mechanism.eq_ignore_ascii_case("PLAIN") {
        let response = if given.is_empty() {
            say(io, "334 ").await?;
            read_line(io).await?
        } else {
            given.to_owned()
        };
        return Some(decoded(&response).is_some_and(|plain| plain == format!("\0{USER}\0{PASSWORD}")));
    }
    if !mechanism.eq_ignore_ascii_case("LOGIN") {
        return Some(false);
    }
    say(io, "334 VXNlcm5hbWU6").await?;
    let user = decoded(&read_line(io).await?);
    say(io, "334 UGFzc3dvcmQ6").await?;
    let password = decoded(&read_line(io).await?);
    Some(user.as_deref() == Some(USER) && password.as_deref() == Some(PASSWORD))
}

async fn say<S: AsyncRead + AsyncWrite + Unpin>(io: &mut BufReader<S>, text: &str) -> Option<()> {
    io.get_mut().write_all(format!("{text}\r\n").as_bytes()).await.ok()?;
    io.get_mut().flush().await.ok()
}

async fn read_line<S: AsyncRead + Unpin>(io: &mut BufReader<S>) -> Option<String> {
    let mut line = String::new();
    (io.read_line(&mut line).await.ok()? > 0).then(|| line.trim_end_matches(['\r', '\n']).to_owned())
}

/// The message up to the line holding only a full stop, each doubled leading stop made single again.
async fn read_data<S: AsyncRead + Unpin>(io: &mut BufReader<S>) -> Option<String> {
    let mut message = String::new();
    loop {
        let line = read_line(io).await?;
        if line == "." {
            return Some(message);
        }
        message.push_str(line.strip_prefix('.').unwrap_or(&line));
        message.push('\n');
    }
}

fn decoded(base64: &str) -> Option<String> {
    String::from_utf8(STANDARD.decode(base64.trim()).ok()?).ok()
}

fn between_brackets(line: &str) -> String {
    let start = line.find('<').map_or(0, |at| at + 1);
    let end = line.rfind('>').unwrap_or(line.len());
    line.get(start..end).unwrap_or_default().to_owned()
}

/// A mail as a reader sees it: its subject unfolded and decoded, its text decoded from base64 when it was sent so.
fn read_mail(to: &str, message: &str) -> Mail {
    let (head, body) = message.split_once("\n\n").unwrap_or((message, ""));
    let mut headers: Vec<String> = Vec::new();
    for line in head.lines() {
        match headers.last_mut() {
            Some(last) if line.starts_with([' ', '\t']) => last.push_str(line),
            _ => headers.push(line.to_owned()),
        }
    }
    let header = |name: &str| {
        headers.iter().find_map(|h| {
            let (key, value) = h.split_once(':')?;
            key.eq_ignore_ascii_case(name).then(|| value.trim().to_owned())
        })
    };
    let text = match header("Content-Transfer-Encoding").as_deref() {
        Some(encoding) if encoding.eq_ignore_ascii_case("base64") => {
            decoded(&body.split_whitespace().collect::<String>()).unwrap_or_default()
        }
        _ => body.to_owned(),
    };
    Mail {
        to: EmailAddress::parse(to).unwrap(),
        subject: header("Subject").map(|s| words(&s)).unwrap_or_default(),
        text: text.replace("\r\n", "\n"),
    }
}

/// A header's value with its encoded words (`=?utf-8?b?…?=`, `=?utf-8?q?…?=`) decoded, the space between two of them
/// dropped.
fn words(value: &str) -> String {
    let mut out = String::new();
    let mut last_was_word = None;
    for token in value.split(' ').filter(|t| !t.is_empty()) {
        let word = encoded_word(token);
        if last_was_word.is_some_and(|last| !(last && word.is_some())) {
            out.push(' ');
        }
        out.push_str(word.as_deref().unwrap_or(token));
        last_was_word = Some(word.is_some());
    }
    out
}

fn encoded_word(token: &str) -> Option<String> {
    let inner = token.strip_prefix("=?")?.strip_suffix("?=")?;
    let mut parts = inner.splitn(3, '?');
    let (_charset, encoding, text) = (parts.next()?, parts.next()?, parts.next()?);
    match encoding {
        "b" | "B" => decoded(text),
        "q" | "Q" => {
            let mut bytes = Vec::new();
            let mut chars = text.bytes();
            while let Some(byte) = chars.next() {
                match byte {
                    b'_' => bytes.push(b' '),
                    b'=' => {
                        let hex = [chars.next()?, chars.next()?];
                        bytes.push(u8::from_str_radix(std::str::from_utf8(&hex).ok()?, 16).ok()?);
                    }
                    other => bytes.push(other),
                }
            }
            String::from_utf8(bytes).ok()
        }
        _ => None,
    }
}
