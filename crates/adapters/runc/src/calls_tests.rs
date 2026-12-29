//! An app calls its team's others by name (decision 0167): `http://<project>.internal` leads to its own port 80, which
//! pasta forwards to its caller port on the server's loopback, where the router listens for its calls alone; the names
//! come from a file of the agent's, shown as its `/etc/hosts`, which the agent rewrites in place as the team's projects
//! change. These make real containers, as root, as the runtime's other tests do.

use std::io::{BufRead, BufReader, Write};
use std::net::{Ipv4Addr, TcpListener};
use std::path::Path;

use weft_ports::{ProcessCalls, Runtime};

use crate::network::attacks::free_app_port;
use crate::runtime::tests::{Fixture, build, eventually, fixture, spec};

/// Calls `api.internal`, says what it answered, then calls `web.internal` until the hosts file names it, and says
/// that too; then `done`.
const CALLER: &str = "\
import time, urllib.request
def call(host):
    with urllib.request.urlopen(f'http://{host}/hello', timeout=5) as answer:
        return answer.read().decode()
print('api', call('api.internal'), flush=True)
while True:
    try:
        print('web', call('web.internal'), flush=True)
        break
    except OSError:
        time.sleep(0.1)
print('done', flush=True)
time.sleep(600)
";

/// A stand-in for the router on a caller port: answers every request with the host and path it was asked for.
fn router_on(port: u16) {
    let listener = TcpListener::bind((Ipv4Addr::LOCALHOST, port)).unwrap();
    std::thread::spawn(move || {
        for mut stream in listener.incoming().flatten() {
            let mut lines = BufReader::new(stream.try_clone().unwrap()).lines().map_while(Result::ok);
            let path = lines.next().unwrap_or_default().split(' ').nth(1).unwrap_or_default().to_owned();
            let host = lines
                .take_while(|line| !line.is_empty())
                .find_map(|line| line.strip_prefix("Host: ").map(str::to_owned))
                .unwrap_or_default();
            let said = format!("{host} {path}");
            let answer = format!("HTTP/1.0 200 OK\r\nContent-Length: {}\r\n\r\n{said}", said.len());
            drop(stream.write_all(answer.as_bytes()));
        }
    });
}

/// Writes `names` over the hosts file at `path`, in place, as the agent does: a container that shows it sees the change.
fn name_in_place(path: &Path, names: &[&str]) {
    let mut said = String::from("127.0.0.1 localhost\n");
    for name in names {
        said.push_str(&format!("127.0.0.1 {name}.internal\n"));
    }
    let mut file = std::fs::OpenOptions::new().write(true).open(path).unwrap();
    file.write_all(said.as_bytes()).unwrap();
    file.set_len(u64::try_from(said.len()).unwrap()).unwrap();
}

#[test]
fn an_app_calls_its_teams_others_by_name_through_its_caller_port() {
    calls_by_name(&fixture());
}

/// An app under `fixture`'s runtime calls its team's others by name, through its caller port, and sees a name the
/// agent adds at once.
pub(crate) fn calls_by_name(fixture: &Fixture) {
    let runtime = fixture.runtime();
    let port = free_app_port();
    router_on(port);
    let hosts = fixture.dir.path().join("calls-hosts");
    std::fs::write(&hosts, "").unwrap();
    name_in_place(&hosts, &["api"]);
    std::fs::set_permissions(&hosts, std::os::unix::fs::PermissionsExt::from_mode(0o644)).unwrap();

    let app = build(fixture, "rev_1");
    std::fs::write(app.join("caller.py"), CALLER).unwrap();
    let mut caller = spec("prj_1.rev_1.web", "exec python3 caller.py", &app);
    caller.env.push(("PORT".to_owned(), free_app_port().to_string()));
    caller.calls = Some(ProcessCalls { port, hosts: hosts.clone(), services: Vec::new() });
    runtime.start(&caller).unwrap();
    eventually(|| runtime.read_output(&caller.id, 0).0.contains("api "));
    let said = runtime.read_output(&caller.id, 0).0;
    assert!(
        said.contains("api api.internal /hello"),
        "the router is asked for the project it calls by name:\n{said}"
    );

    name_in_place(&hosts, &["api", "web"]);
    eventually(|| runtime.read_output(&caller.id, 0).0.contains("done"));
    let said = runtime.read_output(&caller.id, 0).0;
    assert!(said.contains("web web.internal /hello"), "a name added in place is seen at once:\n{said}");
}

#[test]
fn an_app_with_no_calls_sees_the_servers_hosts_and_reaches_nothing_on_port_80() {
    let fixture = fixture();
    let runtime = fixture.runtime();
    let app = build(&fixture, "rev_1");
    std::fs::write(app.join("probe.py"), crate::network::attacks::PROBE).unwrap();
    std::fs::copy("/etc/hosts", app.join("hosts")).unwrap();
    let command = "cmp /etc/hosts hosts && exec python3 probe.py 127.0.0.1:80";
    let mut alone = spec("prj_1.rev_1.web", command, &app);
    alone.env.push(("PORT".to_owned(), free_app_port().to_string()));
    runtime.start(&alone).unwrap();
    eventually(|| runtime.read_output(&alone.id, 0).0.contains("done"));
    let said = runtime.read_output(&alone.id, 0).0;
    assert_eq!(crate::network::attacks::came_to(&said, "127.0.0.1:80").as_deref(), Some("refused"), "{said}");
}
