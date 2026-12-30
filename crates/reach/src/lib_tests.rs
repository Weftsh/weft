use std::io::{BufRead as _, BufReader, Read as _, Write as _, copy};
use std::net::{TcpListener, TcpStream};
use std::sync::atomic::AtomicUsize;
use std::thread;
use std::time::Duration;

use rcgen::{CertificateParams, KeyPair};
use rustls::pki_types::pem::PemObject as _;
use rustls::pki_types::{CertificateDer, PrivateKeyDer};
use rustls::{ServerConfig, ServerConnection, StreamOwned};
use ureq::unversioned::resolver::Resolver as _;
use ureq::unversioned::transport::{NextTimeout, time};
use weft_testkit::TempDir;
use weft_testkit::closing::Closing;

use super::*;

const UNKNOWN: &str = "invalid peer certificate: UnknownIssuer";

/// Each request that arrived: its first line, and its body.
type Asked = Arc<Mutex<Vec<(String, Vec<u8>)>>>;

/// A server behind a certificate that Mozilla's authorities do not hold.
struct Server {
    url: String,
    /// The certificate, as a PEM file holds one.
    own: String,
    asked: Asked,
    /// The connections made, refused ones too.
    came: Arc<AtomicUsize>,
}

/// Listens, and gives each connection to `each` on a thread of its own. The threads end with the test's process.
fn listen(each: impl Fn(TcpStream) + Send + Sync + 'static) -> (String, Arc<AtomicUsize>) {
    let listener = TcpListener::bind("127.0.0.1:0").unwrap();
    let address = listener.local_addr().unwrap().to_string();
    let came = Arc::new(AtomicUsize::new(0));
    let (each, count) = (Arc::new(each), Arc::clone(&came));
    thread::spawn(move || {
        for stream in listener.incoming().flatten() {
            count.fetch_add(1, Ordering::SeqCst);
            let each = Arc::clone(&each);
            thread::spawn(move || each(stream));
        }
    });
    (address, came)
}

impl Server {
    fn start() -> Self {
        Self::named("127.0.0.1")
    }

    /// With a certificate for `name`.
    fn named(name: &str) -> Self {
        let key = KeyPair::generate().unwrap();
        let own = CertificateParams::new(vec![name.to_owned()]).unwrap().self_signed(&key).unwrap().pem();
        let chain = vec![CertificateDer::from_pem_slice(own.as_bytes()).unwrap()];
        let ring = Arc::new(rustls::crypto::ring::default_provider());
        let config = ServerConfig::builder_with_provider(ring)
            .with_safe_default_protocol_versions()
            .unwrap()
            .with_no_client_auth()
            .with_single_cert(chain, PrivateKeyDer::from_pem_slice(key.serialize_pem().as_bytes()).unwrap())
            .unwrap();
        let (config, asked) = (Arc::new(config), Asked::default());
        let asks = Arc::clone(&asked);
        let (address, came) = listen(move |stream| answer(Box::new(stream), &config, &asks));
        Self { url: format!("https://{address}"), own, asked, came }
    }

    fn asked(&self) -> Vec<String> {
        self.asked.lock().unwrap().iter().map(|(first, _)| first.clone()).collect()
    }

    fn came(&self) -> usize {
        self.came.load(Ordering::SeqCst)
    }
}

trait Wire: std::io::Read + std::io::Write {}
impl<T: std::io::Read + std::io::Write> Wire for T {}

/// Answers one request: `/moved` with a redirect to `/`, `/broken` with a 500, and anything else with `{}`. Asked to
/// `CONNECT` as a proxy, it is itself what is behind it.
fn answer(wire: Box<dyn Wire>, config: &Arc<ServerConfig>, asked: &Asked) {
    let tls = ServerConnection::new(Arc::clone(config)).unwrap();
    let mut stream = BufReader::new(StreamOwned::new(tls, wire));
    let (mut head, mut length) = (Vec::new(), 0);
    loop {
        let mut line = String::new();
        // A client that does not trust the certificate leaves here.
        if stream.read_line(&mut line).is_err() || line.is_empty() {
            return;
        }
        if let Some(value) = line.to_ascii_lowercase().strip_prefix("content-length:") {
            length = value.trim().parse().unwrap();
        }
        if line == "\r\n" {
            break;
        }
        head.push(line.trim_end().trim_end_matches(" HTTP/1.1").to_owned());
    }
    let mut body = vec![0; length];
    stream.read_exact(&mut body).unwrap();
    let first = head.swap_remove(0);
    if first.starts_with("CONNECT ") {
        // The other side sends no more until it has this, so nothing is left in the reader.
        let mut through = stream.into_inner();
        through.write_all(b"HTTP/1.1 200 OK\r\n\r\n").unwrap();
        through.flush().unwrap();
        return answer(Box::new(through), config, asked);
    }
    let status = match first.as_str() {
        "GET /moved" => "302 Found\r\nlocation: /",
        "GET /broken" => "500 Internal Server Error",
        _ => "200 OK",
    };
    asked.lock().unwrap().push((first, body));
    let stream = stream.get_mut();
    let _ = write!(stream, "HTTP/1.1 {status}\r\ncontent-length: 2\r\nconnection: close\r\n\r\n{{}}");
    stream.conn.send_close_notify();
    let _ = stream.flush();
}

fn file(dir: &TempDir, name: &str, text: &str) -> PathBuf {
    let path = dir.path().join(name);
    std::fs::write(&path, text).unwrap();
    path
}

/// Asks for `url`, giving up after some seconds.
fn get(trust: &Trust, url: &str) -> Result<u16, ureq::Error> {
    let agent = trust.agent(|config| config.timeout_global(Some(Duration::from_secs(20))));
    agent.get(url).call().map(|answer| answer.status().as_u16())
}

fn refusal(trust: &Trust, url: &str) -> String {
    get(trust, url).unwrap_err().to_string()
}

#[test]
fn a_call_and_a_streamed_file_arrive_once_where_only_the_named_authority_holds_the_certificate() {
    let dir = TempDir::new("reach-arrives");
    let server = Server::start();
    let trust = Trust::new(Some(file(&dir, "own.pem", &server.own)));
    assert_eq!(get(&trust, &server.url).unwrap(), 200);
    assert_eq!(server.asked(), ["GET /"]);

    let bytes: Vec<u8> = (0..3_000_000_u32).map(|n| (n % 251) as u8).collect();
    std::fs::write(dir.path().join("file"), &bytes).unwrap();
    let opened = std::fs::File::open(dir.path().join("file")).unwrap();
    let request = trust.agent(|config| config).put(format!("{}/file", server.url));
    let request = request.header("content-length", bytes.len().to_string());
    let request = request.config().timeout_global(Some(Duration::from_secs(20))).build();
    assert_eq!(request.send(ureq::SendBody::from_owned_reader(opened)).unwrap().status(), 200);
    assert_eq!(server.asked(), ["GET /", "PUT /file"]);
    assert!(server.asked.lock().unwrap()[1].1 == bytes, "the file arrived whole");
}

#[test]
fn a_call_that_neither_trusts_is_refused_unsent_with_both_reasons_and_no_url() {
    let dir = TempDir::new("reach-refused");
    let server = Server::start();
    let signed = format!("{}/file?signature=secret", server.url);
    assert_eq!(refusal(&Trust::default(), &signed), format!("io: {UNKNOWN}"));

    let another = file(&dir, "another.pem", &Server::start().own);
    let refused = refusal(&Trust::new(Some(another.clone())), &signed);
    let by_it = "invalid peer certificate: BadSignature";
    assert_eq!(
        refused,
        format!("io: {UNKNOWN} (SSL_CERT_FILE names {}, and by it: {by_it})", another.display())
    );

    let elsewhere = Server::named("elsewhere.example");
    let named = file(&dir, "elsewhere.pem", &elsewhere.own);
    let refused = refusal(&Trust::new(Some(named.clone())), &format!("{}/?signature=secret", elsewhere.url));
    let both = format!("io: {UNKNOWN} (SSL_CERT_FILE names {}, and by it: ", named.display());
    assert!(refused.starts_with(&both) && refused.contains("not valid for name"), "{refused}");
    assert!(!refused.contains("secret"), "{refused}");
    assert!(server.asked().is_empty() && elsewhere.asked().is_empty(), "nothing was sent");
}

#[test]
fn a_file_it_cannot_use_stops_only_the_calls_that_need_it() {
    let dir = TempDir::new("reach-unread");
    let server = Server::start();
    let plain = Closing::after(1, "{}");
    // A folder is there, and cannot be read as a file, by root either.
    for (path, why) in [
        (dir.path().join("nothing.pem"), "No such file"),
        (dir.path().to_owned(), "Is a directory"),
        (file(&dir, "empty.pem", "no certificate here"), "it holds no certificate"),
    ] {
        let trust = Trust::new(Some(path.clone()));
        assert_eq!(get(&trust, &plain.url).unwrap(), 200);
        let refused = refusal(&trust, &server.url);
        let named = format!("io: {UNKNOWN} (could not read the root certificates in {}: ", path.display());
        assert!(refused.starts_with(&named) && refused.contains(why), "{refused}");
    }
    assert!(server.asked().is_empty());
}

#[test]
fn the_file_is_read_once_for_every_client_and_anew_after_a_refusal() {
    let dir = TempDir::new("reach-mended");
    let server = Server::start();
    let named = file(&dir, "named.pem", &Server::start().own);
    let trust = Trust::new(Some(named.clone()));
    let agent = trust.agent(|config| config);
    assert!(agent.get(&server.url).call().is_err());
    file(&dir, "named.pem", &server.own);
    assert!(agent.get(&server.url).call().is_ok(), "the same client goes on with the mended file");
    std::fs::remove_file(named).unwrap();
    assert_eq!(get(&trust, &server.url).unwrap(), 200, "another client has what was read");
}

#[test]
fn only_a_refused_certificate_has_a_second_try() {
    let dir = TempDir::new("reach-once");
    // A second try would say that it cannot read this.
    let trust = Trust::new(Some(dir.path().join("nothing.pem")));
    let closed = weft_testkit::closed_port();
    let refused = refusal(&trust, &format!("https://{}", closed.address()));
    assert!(refused.contains("Connection refused"), "{refused}");

    let (silent, _) = listen(|_open| thread::sleep(Duration::from_secs(60)));
    let agent = trust.agent(|config| config.timeout_global(Some(Duration::from_millis(300))));
    let late = agent.get(format!("https://{silent}")).call().unwrap_err();
    assert!(matches!(late, ureq::Error::Timeout(ureq::Timeout::Global)), "{late}");

    let server = Server::start();
    let trust = Trust::new(Some(file(&dir, "own.pem", &server.own)));
    let broken = get(&trust, &format!("{}/broken", server.url)).unwrap_err();
    assert!(matches!(broken, ureq::Error::StatusCode(500)), "{broken}");
    assert_eq!(server.asked(), ["GET /broken"]);
    assert_eq!(server.came(), 2, "one connection by each");
}

/// The clock is held, so that a busy machine changes nothing.
#[test]
fn both_tries_together_stay_within_the_time_limit() {
    let dir = TempDir::new("reach-limit");
    let trust = Trust::new(Some(file(&dir, "own.pem", &Server::start().own)));
    let named = trust.named.unwrap();
    let (uri, config, resolver) =
        ("https://127.0.0.1".parse().unwrap(), Config::default(), DefaultResolver::default());
    let began = std::time::Instant::now();
    for reason in [ureq::Timeout::Global, ureq::Timeout::Connect] {
        let after = |took: u64| ConnectionDetails {
            uri: &uri,
            addrs: resolver.empty(),
            config: &config,
            request_level: false,
            resolver: &resolver,
            now: Instant::Exact(began),
            timeout: NextTimeout {
                after: time::Duration::Exact(Duration::from_secs(2)),
                reason,
                ..NextTimeout::default()
            },
            current_time: Arc::new(move || Instant::Exact(began + Duration::from_millis(took))),
            run_connector: Arc::new(|_| unreachable!("there is no proxy")),
            register_shutdown: Arc::new(|_| Ok(())),
        };
        let first = after(1500);
        let second = once_more(&first, &config).unwrap();
        assert_eq!(second.timeout.after, time::Duration::Exact(Duration::from_millis(500)));
        assert_eq!(second.timeout.reason, reason);
        assert_eq!(second.now, Instant::Exact(began + Duration::from_millis(1500)));
        for took in [2000, 2001] {
            let late = named.connect(&after(took), &ureq::Error::HostNotFound).unwrap_err();
            assert!(matches!(late, ureq::Error::Timeout(why) if why == reason), "{late}");
        }
    }
}

#[test]
fn says_once_for_all_its_clients_that_the_named_authorities_let_a_call_through() {
    let dir = TempDir::new("reach-told");
    let server = Server::start();
    let telling = |path| {
        let told = Arc::new(AtomicUsize::new(0));
        let tells = Arc::clone(&told);
        let trust = Trust::telling(Some(path), move || {
            tells.fetch_add(1, Ordering::SeqCst);
        });
        (trust, move || told.load(Ordering::SeqCst))
    };
    let (trust, told) = telling(file(&dir, "own.pem", &server.own));
    assert_eq!(get(&trust, &Closing::after(1, "{}").url).unwrap(), 200);
    assert_eq!(told(), 0, "nothing needed them");
    for _ in 0..2 {
        assert_eq!(get(&trust.clone(), &server.url).unwrap(), 200);
        assert_eq!(told(), 1);
    }
    let (trust, told) = telling(file(&dir, "another.pem", &Server::start().own));
    refusal(&trust, &server.url);
    assert_eq!(told(), 0, "they let nothing through");
}

/// A proxy that passes each connection on, as `CONNECT` asks: its address.
fn proxy() -> (String, Arc<AtomicUsize>) {
    let (address, came) = listen(|near| {
        let mut reader = BufReader::new(near.try_clone().unwrap());
        let (mut asked, mut line) = (String::new(), String::new());
        reader.read_line(&mut asked).unwrap();
        while reader.read_line(&mut line).unwrap() > 2 {
            line.clear();
        }
        let far = TcpStream::connect(asked.split(' ').nth(1).unwrap()).unwrap();
        (&near).write_all(b"HTTP/1.1 200 OK\r\n\r\n").unwrap();
        let (mut from, mut to) = (far.try_clone().unwrap(), near.try_clone().unwrap());
        thread::spawn(move || {
            let _ = copy(&mut from, &mut to);
            let _ = to.shutdown(std::net::Shutdown::Both);
        });
        let _ = copy(&mut reader, &mut &far);
        let _ = far.shutdown(std::net::Shutdown::Write);
    });
    (format!("http://{address}"), came)
}

#[test]
fn a_client_takes_its_settings_as_any_other() {
    let dir = TempDir::new("reach-settings");
    let server = Server::start();
    let trust = Trust::new(Some(file(&dir, "own.pem", &server.own)));
    let moved = format!("{}/moved", server.url);
    assert_eq!(get(&trust, &moved).unwrap(), 200);
    assert_eq!(trust.agent(|config| config.max_redirects(0)).get(&moved).call().unwrap().status(), 302);

    // Both tries go through the proxy, and what trusts the server is not for its settings to say.
    let (address, came) = proxy();
    let anyone = TlsConfig::builder().disable_verification(true).build();
    let through = |trust: &Trust| {
        let proxy = ureq::Proxy::new(&address).unwrap();
        trust.agent(|config| config.proxy(Some(proxy)).tls_config(anyone.clone())).get(&server.url).call()
    };
    assert_eq!(through(&trust).unwrap().status(), 200);
    assert_eq!(came.load(Ordering::SeqCst), 2);
    assert!(through(&Trust::default()).unwrap_err().to_string().contains(UNKNOWN));
}

/// The second try has a connection of its own to the proxy, which must leave the client trusting Mozilla's authorities.
#[test]
fn a_proxy_behind_tls_leaves_the_client_trusting_mozillas_authorities_first() {
    let dir = TempDir::new("reach-tls-proxy");
    let (server, another) = (Server::start(), Server::start());
    let agent = Trust::new(Some(file(&dir, "own.pem", &server.own))).agent(|config| config);
    // With settings of its own, as only such a call leaves the client's connector without authorities until the second.
    let its_own = trusts_only(&file(&dir, "another.pem", &another.own)).unwrap();
    let through = agent.get(&server.url).config().tls_config(its_own);
    let through = through.proxy(Some(ureq::Proxy::new(&server.url).unwrap())).build().call();
    assert_eq!(through.unwrap().status(), 200);
    let before = server.came();
    assert_eq!(before, 4, "each try asked its own authority, then the named one, about the proxy");
    assert_eq!(agent.get(&server.url).call().unwrap().status(), 200);
    assert_eq!(server.came() - before, 2, "Mozilla's refused it before the named one took it");
    assert_eq!(server.asked(), ["GET /", "GET /"]);
    assert!(agent.get(&another.url).call().is_err(), "whom one call trusted, the next does not");
}

/// The proxy that the environment names, which only a program started with it has.
#[test]
fn a_client_goes_through_the_proxy_that_the_environment_names() {
    const NAME: &str = "tests::a_client_goes_through_the_proxy_that_the_environment_names";
    if let Ok(named) = std::env::var("WEFT_REACH_NAMED") {
        let url = std::env::var("WEFT_REACH_URL").unwrap();
        assert_eq!(get(&Trust::new(Some(named.into())), &url).unwrap(), 200);
        return;
    }
    let dir = TempDir::new("reach-proxy");
    let server = Server::start();
    let (address, came) = proxy();
    let mut program = std::process::Command::new(std::env::current_exe().unwrap());
    for name in ["ALL_PROXY", "all_proxy", "https_proxy", "HTTP_PROXY", "http_proxy", "NO_PROXY", "no_proxy"]
    {
        program.env_remove(name);
    }
    program.args(["--exact", NAME]).env("HTTPS_PROXY", address).env("WEFT_REACH_URL", &server.url);
    let ran = program.env("WEFT_REACH_NAMED", file(&dir, "own.pem", &server.own)).output().unwrap();
    assert!(ran.status.success(), "{}", String::from_utf8_lossy(&ran.stdout));
    assert_eq!(came.load(Ordering::SeqCst), 2);
    assert_eq!(server.asked(), ["GET /"]);
}

/// #2234: the other side may close a kept connection just as the next call is written on it.
#[test]
fn a_client_keeps_no_connection_for_its_next_call_unless_it_is_told_to() {
    let vendor = Closing::after(1, "{}");
    let agent = Trust::default().agent(|config| config);
    // Read to its end, as only then a client may keep the connection.
    let call = |agent: &ureq::Agent| agent.get(&vendor.url).call()?.body_mut().read_to_string();
    let twice = |agent: &ureq::Agent| [call(agent).is_ok(), call(agent).is_ok()];
    assert_eq!(twice(&agent), [true, true]);
    assert_eq!(vendor.arrived().len(), 2);
    assert_eq!(twice(&Trust::default().agent(|config| config.max_idle_connections(1))), [true, false]);
}
