//! What an uptime check finds of an app that was killed, whatever else starts on its machine.

use std::net::{Ipv4Addr, SocketAddrV4};
use std::os::unix::process::CommandExt;
use std::process::{Command, Stdio};

use weft_ports::UptimeProbe;

use super::*;
use crate::steps::apps::app_answering;

/// Starts an app on `port` in a process group of its own, as the server's runtime does, and has a check find it up:
/// `None` where it ended instead.
async fn an_app_on(port: u16, probe: &HttpProbe) -> Option<std::process::Child> {
    let mut app = Command::new("python3")
        .args(["-c", &app_answering("hello")])
        .env("PORT", port.to_string())
        .stderr(Stdio::null())
        .process_group(0)
        .spawn()
        .unwrap();
    while !probe.check("https://shop.weft.test/").await.is_up() {
        if app.try_wait().unwrap().is_some() {
            return None;
        }
        tokio::time::sleep(Duration::from_millis(10)).await;
    }
    Some(app)
}

/// Another scenario's app was once started on the port of one just killed: each check after it was answered, so
/// production never went down and nobody was mailed that it had.
#[tokio::test]
async fn an_app_that_was_killed_is_found_down_though_another_app_starts_on_its_port() {
    let data = weft_testkit::TempDir::new("features-killed");
    let project = ProjectId::parse("prj_1").unwrap();
    // Another program may take a free port before the app does: then on another.
    let mut started = None;
    while started.is_none() {
        let at = SocketAddrV4::new(Ipv4Addr::LOCALHOST, weft_testkit::free_port());
        let probe = HttpProbe::via(&format!("http://{at}")).unwrap();
        started = an_app_on(at.port(), &probe).await.map(|app| (app, at, probe));
    }
    let (mut app, at, probe) = started.unwrap();
    std::fs::create_dir(data.path().join("run")).unwrap();
    std::fs::write(data.path().join("run/prj_1.rev_1.web.pid"), format!("{}\n", app.id())).unwrap();
    let sent = serde_json::json!({ "upstreams": { "prj_1/rev_1": [at.to_string()] }, "generation": 1 });
    std::fs::write(data.path().join("upstreams.json"), sent.to_string()).unwrap();

    let died = kill_all_of(&project, data.path());
    app.wait().unwrap();
    let mut another = an_app_on(at.port(), &probe).await;
    let found = probe.check("https://shop.weft.test/").await;
    if let Some(another) = &mut another {
        another.kill().unwrap();
        another.wait().unwrap();
    }
    assert!(!found.is_up(), "the app that was killed answers: {found:?}");
    assert_eq!(died.iter().map(ClosedPort::address).collect::<Vec<_>>(), [at.into()]);
}
