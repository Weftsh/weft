use std::io::{BufRead, BufReader, Write};
use std::os::unix::fs::symlink;
use std::os::unix::net::UnixDatagram;

use weft_testkit::TempDir;
use weft_testkit::time_that_ran::Limit;

use super::*;

/// A releases folder with a router in each version, `current` leading to `current`.
fn releases(dir: &TempDir, versions: &[&str], current: &str) -> PathBuf {
    let releases = dir.path().join("releases");
    for version in versions {
        std::fs::create_dir_all(releases.join(version)).unwrap();
        std::fs::write(releases.join(version).join(BINARY), "router").unwrap();
    }
    symlink(current, releases.join("current")).unwrap();
    releases.canonicalize().unwrap()
}

fn switch(releases: &Path, to: &str) {
    std::fs::remove_file(releases.join("current")).unwrap();
    symlink(to, releases.join("current")).unwrap();
}

#[test]
fn hands_over_once_current_leads_to_another_release() {
    let dir = TempDir::new("handover-successor");
    let releases = releases(&dir, &["1.4.0", "1.5.0"], "1.4.0");
    let running = releases.join("1.4.0").join(BINARY);
    assert_eq!(successor(&running), None, "current still leads to the running router");
    switch(&releases, "1.5.0");
    assert_eq!(successor(&running), Some(releases.join("1.5.0").join(BINARY)));
    // Going back (a halted rollout points current at previous) is followed the same way.
    switch(&releases, "1.4.0");
    assert_eq!(successor(&releases.join("1.5.0").join(BINARY)), Some(running));
}

#[test]
fn hands_over_from_a_release_already_removed() {
    let dir = TempDir::new("handover-removed");
    let releases = releases(&dir, &["1.5.0"], "1.5.0");
    // The kernel names a running binary whose file is gone this way.
    let running = releases.join("1.3.0").join(format!("{BINARY} (deleted)"));
    assert_eq!(successor(&running), Some(releases.join("1.5.0").join(BINARY)));
}

#[test]
fn stays_put_when_not_started_from_a_releases_folder() {
    let dir = TempDir::new("handover-elsewhere");
    std::fs::create_dir_all(dir.path().join("bin")).unwrap();
    std::fs::write(dir.path().join("bin").join(BINARY), "router").unwrap();
    assert_eq!(successor(&dir.path().join("bin").join(BINARY)), None);
    // Nor when current leads to a release with no router in it.
    let releases = releases(&dir, &["1.4.0"], "1.6.0");
    std::fs::create_dir_all(releases.join("1.6.0")).unwrap();
    assert_eq!(successor(&releases.join("1.4.0").join(BINARY)), None);
}

#[test]
fn hands_over_under_systemd_only_where_the_new_router_may_take_the_service() {
    let env = |pairs: &'static [(&'static str, &'static str)]| {
        move |key: &str| pairs.iter().find(|(k, _)| *k == key).map(|(_, v)| (*v).to_owned())
    };
    assert_eq!(cannot_hand_over(env(&[])), None, "started by hand");
    assert_eq!(
        cannot_hand_over(env(&[("INVOCATION_ID", "1"), ("NOTIFY_SOCKET", "/run/systemd/notify")])),
        None
    );
    let why = cannot_hand_over(env(&[("INVOCATION_ID", "1")])).unwrap();
    assert!(why.contains("NotifyAccess=all"), "{why}");
    assert!(why.contains("For one Weft made in a cloud account"), "installing over it is refused: {why}");
}

#[tokio::test]
async fn hands_the_same_listening_sockets_to_the_next_router() {
    let dir = TempDir::new("handover-sockets");
    let http = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
    let https = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
    let sockets = Sockets::of(&http, Some(&https)).unwrap();
    // The old router's side, as `offer` does it, without starting a process.
    let path = dir.path().join(SOCKET);
    let listener = tokio::net::UnixListener::bind(&path).unwrap();
    let taking = tokio::task::spawn_blocking(move || take_over(&path));
    let (stream, _) = listener.accept().await.unwrap();
    send(&stream, &sockets).await.unwrap();
    let taken = taking.await.unwrap().unwrap();
    assert_eq!(taken.http.local_addr().unwrap(), http.local_addr().unwrap());
    assert_eq!(taken.https.as_ref().map(|l| l.local_addr().unwrap()), Some(https.local_addr().unwrap()));
    // A visitor who reached the old router's socket is in the new router's queue: the same socket.
    let _visitor = std::net::TcpStream::connect(http.local_addr().unwrap()).unwrap();
    taken.http.set_nonblocking(false).unwrap();
    taken.http.accept().unwrap();

    // The new router serves: systemd hears it is the service's main process, then the old router does.
    let systemd = UnixDatagram::bind(dir.path().join("notify")).unwrap();
    let mut predecessor = taken.predecessor;
    predecessor.serving_to(Some(dir.path().join("notify").as_os_str())).unwrap();
    let mut said = [0_u8; 64];
    let size = systemd.recv(&mut said).unwrap();
    assert_eq!(std::str::from_utf8(&said[..size]).unwrap(), format!("MAINPID={}\n", std::process::id()));
    let mut reader = tokio::io::BufReader::new(stream);
    let mut line = String::new();
    reader.read_line(&mut line).await.unwrap();
    assert_eq!(line, "serving\n");

    // Once the old router says it is done, the new one carries on at once.
    let handed = Handed { stream: reader.into_inner(), pid: 1 };
    let at_once = Limit::of(Duration::from_secs(5));
    tokio::join!(handed.done(), predecessor.done());
    assert!(!at_once.is_over(), "{:?}", at_once.ran());
}

#[test]
fn tells_systemd_at_an_abstract_name() {
    use std::os::linux::net::SocketAddrExt;
    let name = format!("weft-handover-test-{}", std::process::id());
    let address = std::os::unix::net::SocketAddr::from_abstract_name(name.as_bytes()).unwrap();
    let systemd = UnixDatagram::bind_addr(&address).unwrap();
    tell(std::ffi::OsStr::new(&format!("@{name}")), "MAINPID=7\n").unwrap();
    let mut said = [0_u8; 32];
    let size = systemd.recv(&mut said).unwrap();
    assert_eq!(&said[..size], b"MAINPID=7\n");
}

#[test]
fn refuses_a_handover_that_does_not_say_what_it_sent() {
    let dir = TempDir::new("handover-refused");
    for (said, refusal) in [
        ("hello\n", "did not greet"),
        (&format!("{GREETING} http https\n") as &str, "named 2 sockets and sent 0"),
    ] {
        let path = dir.path().join("handover.sock");
        let _stale = std::fs::remove_file(&path);
        let listener = std::os::unix::net::UnixListener::bind(&path).unwrap();
        let said = said.to_owned();
        let old = std::thread::spawn(move || {
            let (mut stream, _) = listener.accept().unwrap();
            stream.write_all(said.as_bytes()).unwrap();
            // Held open until the new router has read it.
            let mut rest = String::new();
            let _read = BufReader::new(stream).read_line(&mut rest);
        });
        let refused = take_over(&path).unwrap_err();
        assert!(refused.contains(refusal), "{refused}");
        old.join().unwrap();
    }
}
