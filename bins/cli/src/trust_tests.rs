//! Whose word the command takes for a server's certificate (decision 2231), command by command: Mozilla's authorities',
//! and where those refuse it, those in the file that `SSL_CERT_FILE` names in its own environment.

use std::io::{BufRead, BufReader, Read, Write};
use std::net::{TcpListener, TcpStream};
use std::path::PathBuf;
use std::sync::{Arc, Mutex};
use std::thread;

use weft_contracts::{CreateUpload, ErrorCode};
use weft_testkit::TempDir;
use weft_testkit::own_authority::OwnAuthority;

use crate::login::code_tests::come_back;

/// What a signed URL and a log's grant hold, which no message may.
const SECRET: &str = "the-secret-part";

/// A call's method and path, and its body.
type Call = (String, Vec<u8>);

/// A control plane, a team's bucket and a server's router in one, at `plain`, and `proxy` in front of it with a
/// certificate of its own. Every link it hands out leads through the proxy.
struct Network {
    plain: String,
    proxy: OwnAuthority,
    /// Each call that arrived, however it came.
    arrived: Arc<Mutex<Vec<Call>>>,
    /// The folder the commands run in, whose `.env` names the proxy's authority too.
    folder: TempDir,
}

impl Network {
    fn new() -> Self {
        let listener = TcpListener::bind("127.0.0.1:0").unwrap();
        let plain = format!("http://{}", listener.local_addr().unwrap());
        let proxy = OwnAuthority::before(&plain);
        let arrived = Arc::new(Mutex::new(Vec::new()));
        let (links, kept) = (proxy.url.clone(), Arc::clone(&arrived));
        thread::spawn(move || {
            for stream in listener.incoming().flatten() {
                let call = read(&stream);
                let asked = call.0.clone();
                // Kept before it is answered: from then on the command may be over, and its test counts the calls.
                kept.lock().unwrap().push(call);
                answer(stream, &asked, &links);
            }
        });
        let folder = TempDir::new("cli-trust");
        std::fs::create_dir(folder.path().join("app")).unwrap();
        std::fs::write(folder.path().join("app/index.html"), "<h1>shop</h1>").unwrap();
        std::fs::write(folder.path().join("a.bin"), file()).unwrap();
        let named = format!("SSL_CERT_FILE={}\n", proxy.file().display());
        std::fs::write(folder.path().join(".env"), named).unwrap();
        Self { plain, proxy, arrived, folder }
    }

    /// The environment of a command that calls the control plane at `api`.
    fn env(&self, api: &str, roots: Option<PathBuf>) -> impl Fn(&str) -> Option<String> + Send + 'static {
        let (api, folder) = (api.to_owned(), self.folder.path().display().to_string());
        move |name| match name {
            "WEFT_API_URL" => Some(api.clone()),
            "WEFT_CONFIG_DIR" => Some(format!("{folder}/config")),
            "PWD" => Some(folder.clone()),
            "SSL_CERT_FILE" => roots.as_ref().map(|file| file.display().to_string()),
            _ => None,
        }
    }

    /// `weft <command>`: its exit code, what it printed and what it said went wrong.
    fn weft(&self, command: &str, api: &str, roots: Option<PathBuf>) -> (i32, String, String) {
        let argv = format!("weft --token wbt_1 {command}");
        let (mut out, mut err) = (Vec::new(), Vec::new());
        let argv = argv.split(' ').map(str::to_owned);
        let code = crate::run(argv, self.env(api, roots), &mut std::io::empty(), &mut out, &mut err);
        (code, String::from_utf8(out).unwrap(), String::from_utf8(err).unwrap())
    }

    /// The bodies of the calls that start with `call`, a method and a path.
    fn sent(&self, call: &str) -> Vec<Vec<u8>> {
        let arrived = self.arrived.lock().unwrap();
        arrived.iter().filter(|(made, _)| made.starts_with(call)).map(|(_, body)| body.clone()).collect()
    }
}

/// Larger than any buffer on its way.
fn file() -> Vec<u8> {
    (0..3_000_000_u32).map(|n| u8::try_from(n % 251).unwrap()).collect()
}

/// Reads one call from `stream`.
fn read(stream: &TcpStream) -> Call {
    let mut reader = BufReader::new(stream);
    let mut head = String::new();
    while !head.ends_with("\r\n\r\n") {
        assert_ne!(reader.read_line(&mut head).unwrap(), 0, "cut off: {head}");
    }
    let lower = head.to_ascii_lowercase();
    let length = lower.lines().find_map(|line| line.strip_prefix("content-length: ")?.parse().ok());
    let mut body = Vec::new();
    reader.take(length.unwrap_or(0)).read_to_end(&mut body).unwrap();
    (head.split(' ').take(2).collect::<Vec<_>>().join(" "), body)
}

/// Answers `call`, a method and a path, with links that lead to `links`, and closes the connection.
fn answer(mut stream: TcpStream, call: &str, links: &str) {
    let blob = |method: &str| {
        let url = format!("{links}/bucket/a.bin?X-Amz-Signature={SECRET}");
        format!(r#"{{"project":"shop","path":"a.bin","method":"{method}","url":"{url}","expires_at":0}}"#)
    };
    let router = |what: &str| {
        format!(
            r#"{{"links":[{{"server":"srv_a","url":"{links}/.weft/{what}?grant={SECRET}","expires_at":1}}]}}"#
        )
    };
    let said = match call.split('?').next().unwrap() {
        "GET /v1/me" => r#"{"operator":true}"#.to_owned(),
        "POST /v1/auth/cli/token" => {
            r#"{"login":"octocat","token":"wbt_2","expires_at":7776001000,"days":90}"#.to_owned()
        }
        "POST /v1/projects/shop/blobs" => blob("PUT"),
        "GET /v1/projects/shop/blobs/url" => blob("GET"),
        "POST /v1/projects/shop/uploads" => format!(
            r#"{{"id":"up_1","project":"shop","place":"bucket","method":"PUT","url":"{links}/bucket/folder?X-Amz-Signature={SECRET}","bytes":1,"expires_at":0}}"#
        ),
        "POST /v1/projects/shop/deployments" => {
            r#"{"id":"dep_1","branch":"main","status":"building","production":false,"url":"https://shop.test","created_at":0}"#.to_owned()
        }
        "GET /v1/projects/shop/logs/whole" => router("logs"),
        "GET /v1/projects/shop/metrics/full" => router("metrics"),
        "GET /.weft/logs" => "2026-12-02T14:00:01.000Z web hello\n".to_owned(),
        "GET /.weft/metrics" => {
            r#"{"from":0,"to":0,"step":60,"points":[],"routes":[],"slowest":[]}"#.to_owned()
        }
        _ => String::new(),
    };
    let said = if call.starts_with("GET /bucket/") { file() } else { said.into_bytes() };
    write!(stream, "HTTP/1.1 200 OK\r\ncontent-length: {}\r\nconnection: close\r\n\r\n", said.len()).unwrap();
    // A client that hung up has nothing more to learn.
    let _ = stream.write_all(&said);
}

/// Each command that calls the bucket or a router by a link, and the call to them that it makes.
const BY_A_LINK: [(&str, &str); 5] = [
    ("blobs put shop --file a.bin --path a.bin", "PUT /bucket/a.bin"),
    ("blobs get shop --path a.bin --out got.bin", "GET /bucket/a.bin"),
    ("deploy shop --folder app", "PUT /bucket/folder"),
    ("logs shop --whole", "GET /.weft/logs"),
    ("metrics shop --full", "GET /.weft/metrics"),
];

#[test]
fn every_call_goes_by_the_named_authority_once_and_whole_and_nothing_is_said_of_it() {
    let net = Network::new();
    for (command, call) in [("whoami", "GET /v1/me")].into_iter().chain(BY_A_LINK) {
        let (code, out, err) = net.weft(command, &net.proxy.url, Some(net.proxy.file()));
        assert_eq!((code, err.as_str()), (0, ""), "{command}: {out}");
        assert!(!out.contains("SSL_CERT_FILE") && !out.contains("authority"), "{command}: {out}");
        assert_eq!(net.sent(call).len(), 1, "{command}");
    }
    assert_eq!(net.proxy.reached().len(), net.arrived.lock().unwrap().len(), "every call came by the proxy");
    assert!(net.sent("PUT /bucket/a.bin") == [file()], "the file arrived whole");
    assert!(std::fs::read(net.folder.path().join("got.bin")).unwrap() == file(), "and came back whole");
    let said: CreateUpload = serde_json::from_slice(&net.sent("POST /v1/projects/shop/uploads")[0]).unwrap();
    let folder = &net.sent("PUT /bucket/folder")[0];
    assert_eq!(weft_adapter_crypto::sha256_hex(folder), said.sha256, "the folder arrived whole");
}

#[test]
fn no_call_reaches_a_server_whose_certificate_nobody_named_holds_and_no_link_is_told() {
    let net = Network::new();
    let another = OwnAuthority::start(|_| (200, "{}"));
    let missing = net.folder.path().join("missing.pem");
    for roots in [None, Some(PathBuf::new()), Some(another.file()), Some(missing)] {
        // The control plane is reached directly where another call is what is refused.
        let by_a_link = BY_A_LINK.map(|(command, _)| (command, net.plain.as_str()));
        for (command, api) in [("whoami", net.proxy.url.as_str())].into_iter().chain(by_a_link) {
            let (code, out, err) = net.weft(command, api, roots.clone());
            assert_eq!(code, ErrorCode::Unavailable.exit_code(), "{command}: {out}{err}");
            let mozillas = err.find("invalid peer certificate: UnknownIssuer");
            assert!(mozillas.is_some(), "{command}: {err}");
            match roots.as_ref().map(|file| file.display().to_string()).filter(|file| !file.is_empty()) {
                Some(file) => assert!(err.find(&file) > mozillas, "{command}: {err}"),
                None => assert!(!err.contains("SSL_CERT_FILE"), "{command}: {err}"),
            }
            assert!(!format!("{out}{err}").contains(SECRET), "{command}: {out}{err}");
        }
    }
    assert_eq!(net.proxy.reached(), [""; 0]);
}

#[test]
fn a_missing_file_stops_no_command_that_does_not_need_it() {
    let net = Network::new();
    let (code, _, err) = net.weft("whoami", &net.plain, Some(net.folder.path().join("missing.pem")));
    assert_eq!((code, err.as_str()), (0, ""));
}

/// `weft login` through the proxy, from the page it prints to the token it keeps: its exit code and what it said went
/// wrong.
fn signs_in(net: &Network, roots: Option<PathBuf>) -> (i32, String) {
    let (said, mut out) = std::io::pipe().unwrap();
    let env = net.env(&net.proxy.url, roots);
    let ends = thread::spawn(move || {
        let (argv, mut err) = (["weft", "login", "--no-browser"].map(str::to_owned), Vec::new());
        let code = crate::run(argv, env, &mut std::io::empty(), &mut out, &mut err);
        (code, String::from_utf8(err).unwrap())
    });
    let mut said = BufReader::new(said).lines().map(Result::unwrap);
    let page = said.find(|line| line.contains("/v1/auth/cli?")).unwrap();
    come_back(page.trim(), "login=octocat&code=the-code");
    // Read to its end, for the command to be able to say the rest.
    said.for_each(drop);
    ends.join().unwrap()
}

#[test]
fn a_sign_ins_code_becomes_a_token_by_the_named_authority_alone() {
    let net = Network::new();
    let another = OwnAuthority::start(|_| (200, "{}"));
    let kept = net.folder.path().join("config/credentials.json");
    for roots in [None, Some(another.file())] {
        let (code, err) = signs_in(&net, roots);
        assert_eq!(code, ErrorCode::Unavailable.exit_code(), "{err}");
        assert!(err.contains("UnknownIssuer") && !err.contains("the-code"), "{err}");
        assert!(!kept.exists(), "a token was kept");
    }
    assert_eq!(net.proxy.reached(), [""; 0]);
    assert_eq!(signs_in(&net, Some(net.proxy.file())), (0, String::new()));
    assert!(std::fs::read_to_string(&kept).unwrap().contains("wbt_2"));
    assert_eq!(net.proxy.reached(), ["POST /v1/auth/cli/token"]);
}
