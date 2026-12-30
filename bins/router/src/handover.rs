//! Moving to the next release with nobody refused (decision 0115, `specs/tla/RouterHandover.tla`). A router started
//! from a releases folder looks at where `current` leads every two seconds; when it leads to another release's
//! router, it starts that router and hands it its listening sockets over a Unix socket in the data folder, the same
//! sockets with the same queue. The new router says hello to the agent, takes connections, tells systemd it is the
//! service's main process and says it serves; only then does the old one stop taking connections, drain, write its
//! last report and say it is done, and only then does the new one report. One that cannot serve changes nothing.

use std::io::{IoSlice, IoSliceMut};
use std::mem::MaybeUninit;
use std::os::fd::{AsFd, OwnedFd};
use std::os::unix::fs::PermissionsExt;
use std::path::{Path, PathBuf};
use std::process::Stdio;
use std::sync::Arc;
use std::time::{Duration, Instant};

use rustix::net::{
    RecvAncillaryBuffer, RecvAncillaryMessage, RecvFlags, SendAncillaryBuffer, SendAncillaryMessage,
    SendFlags,
};
use tokio::io::{AsyncBufReadExt, AsyncWriteExt, BufReader};
use tokio::net::UnixStream;
use weft_domain::ServerReach;

use crate::stopping::DRAIN;

/// Where a new router finds the one it takes over from.
pub const TAKE_OVER: &str = "WEFT_ROUTER_TAKE_OVER";
/// How long a new router waits for the agent to answer its hello before giving up the handover. The old router serves
/// meanwhile. An install moves `current` and restarts the agent together, as an agent taking a release does, and the
/// next agent answers only once the one before has finished its job (systemd allows it 90 s) and it has started.
pub const HELLO_WITHIN: Duration = Duration::from_secs(150);
const SOCKET: &str = "router-handover.sock";
const BINARY: &str = "weft-router";
/// The handover's first words, then the names of the sockets it carries, in their order. A new release reads what
/// the release before it sends, so this only ever grows.
const GREETING: &str = "weft-router-handover 1";
const LOOK_EVERY: Duration = Duration::from_secs(2);
const SERVE_WITHIN: Duration = Duration::from_secs(HELLO_WITHIN.as_secs() + 30);
const TRY_AGAIN_AFTER: Duration = Duration::from_secs(60);
/// How long a new router waits for the old one's last report: its drain, and some.
const DONE_WITHIN: Duration = Duration::from_secs(DRAIN.as_secs() + 10);

/// The listening sockets a router serves on, held to hand over.
#[derive(Debug)]
pub struct Sockets {
    http: OwnedFd,
    https: Option<OwnedFd>,
}

impl Sockets {
    /// Copies of the sockets `http` and `https` (closed on exec, as every socket the router opens).
    pub fn of(http: &impl AsFd, https: Option<&impl AsFd>) -> std::io::Result<Self> {
        let https = https.map(|https| https.as_fd().try_clone_to_owned()).transpose()?;
        Ok(Self { http: http.as_fd().try_clone_to_owned()?, https })
    }
}

/// The router `current` leads to, when this one (`exe`, as the kernel names it) was started from a releases folder
/// (`<releases>/<version>/weft-router`) and it is another.
pub fn successor(exe: &Path) -> Option<PathBuf> {
    let releases = exe.parent()?.parent()?;
    // ast-grep-ignore: build-path-judged-apart -- the releases folder is the agent's own, which no build can write.
    let next = releases.join("current").join(BINARY).canonicalize().ok()?;
    (next != exe).then_some(next)
}

/// Why this router cannot hand over, if it cannot: under systemd, a unit that does not let the new router say it is
/// the service's main process (`NotifyAccess=all` sets `NOTIFY_SOCKET`) would restart the service when the old one
/// exits.
pub fn cannot_hand_over(env: impl Fn(&str) -> Option<String>) -> Option<String> {
    (env("INVOCATION_ID").is_some() && env("NOTIFY_SOCKET").is_none()).then(|| {
        format!(
            "its systemd unit lacks NotifyAccess=all, which lets the router move to new releases. {}",
            ServerReach::newest_agent_either_way("<server>")
        )
    })
}

/// The old router's side, once the new one serves: tells it this one is done.
#[derive(Debug)]
pub struct Handed {
    stream: UnixStream,
    pub pid: u32,
}

impl Handed {
    /// This router has drained and written its last report: the new one reports from here on.
    pub async fn done(mut self) {
        if let Err(error) = self.stream.write_all(b"done\n").await {
            tracing::warn!(%error, "could not tell the next router this one is done: it carries on regardless");
        }
    }
}

/// Follows the release this router was started from: returns once the router `current` leads to serves, or never.
pub async fn follow(data_dir: PathBuf, exe: PathBuf, sockets: Arc<Sockets>) -> Handed {
    if let Some(why) = cannot_hand_over(|key| std::env::var(key).ok()) {
        say_it_stays(&exe, &why);
        return std::future::pending().await;
    }
    let mut failed: Option<(PathBuf, Instant)> = None;
    loop {
        tokio::time::sleep(LOOK_EVERY).await;
        let Some(next) = successor(&exe) else { continue };
        if failed.as_ref().is_some_and(|(path, at)| *path == next && at.elapsed() < TRY_AGAIN_AFTER) {
            continue;
        }
        tracing::info!(path = %next.display(), "the release changed: handing over to its router");
        match offer(&data_dir, &next, &sockets).await {
            Ok(handed) => return handed,
            Err(why) => {
                say_it_serves_on(&next, &why);
                failed = Some((next, Instant::now()));
            }
        }
    }
}

/// Says that this router, started from a release, will not follow the next.
fn say_it_stays(exe: &Path, why: &str) {
    if exe.parent().and_then(Path::parent).is_some_and(|releases| releases.join("current").exists()) {
        tracing::warn!(error = why, "this router will not move to a new release by itself");
    }
}

fn say_it_serves_on(next: &Path, why: &str) {
    let path = next.display();
    tracing::error!(%path, error = why, "the next router did not take over: this one serves on");
}

/// A started router, stopped if the handover goes no further.
struct Started(Option<tokio::process::Child>);

impl Drop for Started {
    fn drop(&mut self) {
        if let Some(child) = &mut self.0 {
            let _killed = child.start_kill();
        }
    }
}

/// The handover socket, removed once the handover is over either way.
struct Listening(PathBuf);

impl Drop for Listening {
    fn drop(&mut self) {
        let _removed = std::fs::remove_file(&self.0);
    }
}

/// Starts `next` and hands it the sockets; succeeds once it says it serves.
async fn offer(data_dir: &Path, next: &Path, sockets: &Sockets) -> Result<Handed, String> {
    let path = data_dir.join(SOCKET);
    let _stale = tokio::fs::remove_file(&path).await;
    let listener = tokio::net::UnixListener::bind(&path)
        .map_err(|e| format!("cannot listen on {}: {e}", path.display()))?;
    let _listening = Listening(path.clone());
    let private = std::fs::Permissions::from_mode(0o600);
    tokio::fs::set_permissions(&path, private).await.map_err(|e| e.to_string())?;
    let child = tokio::process::Command::new(next).env(TAKE_OVER, &path).stdin(Stdio::null()).spawn();
    let mut started = Started(Some(child.map_err(|e| format!("it would not start: {e}"))?));
    let handing = async {
        let child = started.0.as_mut().ok_or("no router was started")?;
        let pid = child.id().ok_or("it exited at once")?;
        let stream = tokio::select! {
            accepted = listener.accept() => accepted.map_err(|e| e.to_string())?.0,
            status = child.wait() => return Err(format!("it exited: {}", said(status))),
        };
        // The sockets go to the router this one started, and to nothing else that can reach the folder.
        let peer = rustix::net::sockopt::socket_peercred(&stream).map_err(|e| e.to_string())?;
        if u32::try_from(peer.pid.as_raw_nonzero().get()).ok() != Some(pid) {
            return Err(format!("process {} asked for the sockets, not {pid}", peer.pid.as_raw_nonzero()));
        }
        send(&stream, sockets).await.map_err(|e| format!("cannot hand it the sockets: {e}"))?;
        let mut reader = BufReader::new(stream);
        let mut line = String::new();
        tokio::select! {
            read = reader.read_line(&mut line) => { read.map_err(|e| e.to_string())?; }
            status = child.wait() => return Err(format!("it exited: {}", said(status))),
        }
        match line.trim_end() {
            "serving" => Ok(Handed { stream: reader.into_inner(), pid }),
            "" => Err("it closed the handover without serving".to_owned()),
            other => Err(format!("it said {other:?}")),
        }
    };
    let handed = tokio::time::timeout(SERVE_WITHIN, handing)
        .await
        .map_err(|_| format!("it did not serve within {} s", SERVE_WITHIN.as_secs()))??;
    // It serves: it is no longer this router's to stop.
    drop(started.0.take());
    Ok(handed)
}

fn said(status: std::io::Result<std::process::ExitStatus>) -> String {
    status.map_or_else(|e| e.to_string(), |s| s.to_string())
}

/// Sends the greeting, naming each socket, with the sockets themselves.
async fn send(stream: &UnixStream, sockets: &Sockets) -> std::io::Result<()> {
    let mut fds = vec![sockets.http.as_fd()];
    let mut words = format!("{GREETING} http");
    if let Some(https) = &sockets.https {
        fds.push(https.as_fd());
        words.push_str(" https");
    }
    words.push('\n');
    loop {
        stream.writable().await?;
        let mut space = [MaybeUninit::uninit(); rustix::cmsg_space!(ScmRights(2))];
        let mut control = SendAncillaryBuffer::new(&mut space);
        if !control.push(SendAncillaryMessage::ScmRights(&fds)) {
            return Err(std::io::Error::other("the sockets do not fit in one message"));
        }
        match rustix::net::sendmsg(
            stream,
            &[IoSlice::new(words.as_bytes())],
            &mut control,
            SendFlags::empty(),
        ) {
            Ok(sent) if sent == words.len() => return Ok(()),
            Ok(sent) => return Err(std::io::Error::other(format!("only {sent} bytes of the greeting went"))),
            Err(rustix::io::Errno::AGAIN) => {}
            Err(error) => return Err(error.into()),
        }
    }
}

/// What a new router took over: the old router's listening sockets, and the way to tell it how things go.
#[derive(Debug)]
pub struct Taken {
    pub http: std::net::TcpListener,
    pub https: Option<std::net::TcpListener>,
    pub predecessor: Predecessor,
}

/// The router this one took over from.
#[derive(Debug)]
pub struct Predecessor(std::os::unix::net::UnixStream);

/// Takes the sockets from the router listening at `path`. Blocking: a new router does it once, as it starts.
pub fn take_over(path: &Path) -> Result<Taken, String> {
    let failed = |e: std::io::Error| format!("cannot take over from {}: {e}", path.display());
    let stream = std::os::unix::net::UnixStream::connect(path).map_err(failed)?;
    stream.set_read_timeout(Some(SERVE_WITHIN)).map_err(failed)?;
    let mut words = [0_u8; 256];
    let mut space = [MaybeUninit::uninit(); rustix::cmsg_space!(ScmRights(2))];
    let mut control = RecvAncillaryBuffer::new(&mut space);
    let mut iov = [IoSliceMut::new(&mut words)];
    let got = rustix::net::recvmsg(&stream, &mut iov, &mut control, RecvFlags::CMSG_CLOEXEC)
        .map_err(|e| failed(e.into()))?;
    let mut fds: Vec<OwnedFd> = Vec::new();
    for message in control.drain() {
        if let RecvAncillaryMessage::ScmRights(rights) = message {
            fds.extend(rights);
        }
    }
    let text = words.get(..got.bytes).and_then(|w| std::str::from_utf8(w).ok()).unwrap_or_default();
    let names =
        text.trim_end().strip_prefix(GREETING).ok_or_else(|| format!("it did not greet: {text:?}"))?;
    let names: Vec<&str> = names.split_whitespace().collect();
    if names.len() != fds.len() {
        return Err(format!("it named {} sockets and sent {}", names.len(), fds.len()));
    }
    let (mut http, mut https) = (None, None);
    for (name, fd) in names.into_iter().zip(fds) {
        let listener = std::net::TcpListener::from(fd);
        listener.set_nonblocking(true).map_err(failed)?;
        match name {
            "http" => http = Some(listener),
            "https" => https = Some(listener),
            // A socket a later release added, which this one does not serve: closed here, kept open by the other.
            _ => {}
        }
    }
    let http = http.ok_or("it sent no HTTP socket")?;
    Ok(Taken { http, https, predecessor: Predecessor(stream) })
}

impl Predecessor {
    /// This router serves: systemd is told it is the service's main process now, then the old router, which stops.
    pub fn serving(&mut self) -> Result<(), String> {
        self.serving_to(std::env::var_os("NOTIFY_SOCKET").as_deref())
    }

    /// As `serving`, with systemd's notification socket, when it gave one.
    fn serving_to(&mut self, systemd: Option<&std::ffi::OsStr>) -> Result<(), String> {
        if let Some(systemd) = systemd {
            tell(systemd, &format!("MAINPID={}\n", std::process::id()))?;
        }
        std::io::Write::write_all(&mut self.0, b"serving\n")
            .map_err(|e| format!("cannot tell the old router: {e}"))
    }

    /// Waits until the old router has written its last report and said so, or gone, or not for long.
    pub async fn done(self) {
        let waiting = tokio::task::spawn_blocking(move || {
            let mut line = String::new();
            let _timeout = self.0.set_read_timeout(Some(DONE_WITHIN));
            let _read = std::io::BufRead::read_line(&mut std::io::BufReader::new(&self.0), &mut line);
        });
        let _waited = waiting.await;
    }
}

/// Sends `state` to systemd's notification socket at `path` (an abstract name when it starts with `@`).
fn tell(path: &std::ffi::OsStr, state: &str) -> Result<(), String> {
    let failed = |e: std::io::Error| format!("cannot tell systemd {}: {e}", state.trim_end());
    let socket = std::os::unix::net::UnixDatagram::unbound().map_err(failed)?;
    let bytes = std::os::unix::ffi::OsStrExt::as_bytes(path);
    if let Some(name) = bytes.strip_prefix(b"@") {
        use std::os::linux::net::SocketAddrExt;
        let address = std::os::unix::net::SocketAddr::from_abstract_name(name).map_err(failed)?;
        socket.send_to_addr(state.as_bytes(), &address).map_err(failed)?;
    } else {
        socket.send_to(state.as_bytes(), path).map_err(failed)?;
    }
    Ok(())
}

#[cfg(test)]
#[path = "handover_tests.rs"]
mod tests;
