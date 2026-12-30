//! The adapter against an SSH server in this process (russh's own), which answers as the contract's server
//! does: no test reaches a real machine. The server lets `deploy` in with a key its `authorized_keys` holds, in a
//! home of its own, or with its password, and runs a key edit's script with a real `sh` in that home, so the
//! contract holds the script itself. The command that outlasts its wait says what it says and never ends.

use std::path::PathBuf;

use russh::server::{self, Auth, Msg, Session, VerifiedPublicKey};
use russh::{Channel, ChannelId};
use weft_domain::SshTarget;
use weft_ports::KEY_EDIT_COMMAND;
use weft_testkit::TempDir;
use weft_testkit::remote_shell::{OUTLASTS, TestServer, answer};
use weft_testkit::time_that_ran::Limit;

use super::*;

const OURS: &str = "0101010101010101010101010101010101010101010101010101010101010101";
const THEIRS: &str = "0202020202020202020202020202020202020202020202020202020202020202";
const HOST: &str = "0303030303030303030303030303030303030303030303030303030303030303";
const OTHER_HOST: &str = "0404040404040404040404040404040404040404040404040404040404040404";
const OWN: &str = "0505050505050505050505050505050505050505050505050505050505050505";
const FRESH: &str = "0606060606060606060606060606060606060606060606060606060606060606";
const PASSWORD: &str = "correct horse";
/// A password the stand-in takes and never answers.
const STALLS: &str = "wait for me";

fn public(seed: &str) -> PublicKey {
    private_key(seed).unwrap().public_key().clone()
}

fn line(seed: &str, comment: &str) -> String {
    format!("{} {comment}", public(seed).to_openssh().unwrap())
}

/// One client's connection: the user `deploy`'s home, and the command and input of its channel.
struct Stand {
    home: Arc<PathBuf>,
    command: String,
    stdin: Vec<u8>,
}

impl Stand {
    /// What a command does: a key edit's script runs in a real `sh`; anything else is answered as the contract's
    /// server answers.
    fn answer(&self) -> (u32, Vec<u8>, Vec<u8>) {
        if self.command != KEY_EDIT_COMMAND {
            return answer(&self.command, &self.stdin);
        }
        let ran = std::process::Command::new("sh")
            .arg("-s")
            .env("HOME", self.home.as_path())
            .stdin(std::process::Stdio::piped())
            .stdout(std::process::Stdio::piped())
            .stderr(std::process::Stdio::piped())
            .spawn()
            .and_then(|mut child| {
                if let Some(mut input) = child.stdin.take() {
                    std::io::Write::write_all(&mut input, &self.stdin)?;
                }
                child.wait_with_output()
            });
        match ran {
            Ok(out) => (out.status.code().map_or(255, |code| code as u32), out.stdout, out.stderr),
            Err(error) => (255, Vec::new(), error.to_string().into_bytes()),
        }
    }
}

impl server::Handler for Stand {
    type Error = russh::Error;

    async fn auth_publickey(&mut self, user: &str, key: VerifiedPublicKey<'_>) -> Result<Auth, Self::Error> {
        let file = std::fs::read_to_string(self.home.join(".ssh/authorized_keys")).unwrap_or_default();
        let held = file.lines().any(|line| same_key(line, key.public_key));
        Ok(if user == "deploy" && held { Auth::Accept } else { Auth::reject() })
    }

    async fn auth_password(&mut self, user: &str, password: &str) -> Result<Auth, Self::Error> {
        if password == STALLS {
            std::future::pending::<()>().await;
        }
        Ok(if user == "deploy" && password == PASSWORD { Auth::Accept } else { Auth::reject() })
    }

    async fn channel_open_session(
        &mut self,
        _channel: Channel<Msg>,
        reply: server::ChannelOpenHandle,
        _session: &mut Session,
    ) -> Result<(), Self::Error> {
        reply.accept().await;
        Ok(())
    }

    async fn exec_request(
        &mut self,
        channel: ChannelId,
        data: &[u8],
        session: &mut Session,
    ) -> Result<(), Self::Error> {
        self.command = String::from_utf8_lossy(data).into_owned();
        session.channel_success(channel)
    }

    async fn data(
        &mut self,
        _channel: ChannelId,
        data: &[u8],
        _session: &mut Session,
    ) -> Result<(), Self::Error> {
        self.stdin.extend_from_slice(data);
        Ok(())
    }

    async fn channel_eof(&mut self, channel: ChannelId, session: &mut Session) -> Result<(), Self::Error> {
        let (status, stdout, stderr) = self.answer();
        if !stdout.is_empty() {
            session.data(channel, stdout)?;
        }
        if !stderr.is_empty() {
            session.extended_data(channel, 1, stderr)?;
        }
        if self.command == OUTLASTS {
            // It runs on: no status, and the channel stays open.
            return Ok(());
        }
        session.exit_status_request(channel, status)?;
        session.eof(channel)?;
        session.close(channel)
    }
}

async fn make() -> (SshShell, TestServer) {
    let config = Arc::new(server::Config {
        keys: vec![private_key(HOST).unwrap()],
        auth_rejection_time: Duration::from_millis(10),
        auth_rejection_time_initial: Some(Duration::ZERO),
        ..server::Config::default()
    });
    let home = TempDir::new("ssh-stand");
    std::fs::create_dir_all(home.path().join(".ssh")).unwrap();
    let keys = format!("{}\n{}\n", line(OWN, "owner@laptop"), line(OURS, "weft@srv_1"));
    std::fs::write(home.path().join(".ssh/authorized_keys"), keys).unwrap();
    let home_path = Arc::new(home.path().to_path_buf());
    let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let port = listener.local_addr().unwrap().port().to_string();
    tokio::spawn(async move {
        // The home lives as long as the server does.
        let _home = home;
        while let Ok((stream, _)) = listener.accept().await {
            let stand = Stand { home: Arc::clone(&home_path), command: String::new(), stdin: Vec::new() };
            let config = Arc::clone(&config);
            tokio::spawn(async move {
                if let Ok(session) = server::run_stream(config, stream, stand).await {
                    let _ended = session.await;
                }
            });
        }
    });
    let server = TestServer {
        target: SshTarget::parse("127.0.0.1", Some("deploy"), Some(&port)).unwrap(),
        key: OURS.to_owned(),
        stranger: THEIRS.to_owned(),
        other_host_key: public(OTHER_HOST).to_openssh().unwrap(),
        own_key: OWN.to_owned(),
        password: PASSWORD.to_owned(),
        fresh_key: FRESH.to_owned(),
        fresh_line: line(FRESH, "weft@srv_1"),
    };
    (SshShell::default(), server)
}

fn run<F: std::future::Future>(future: F) -> F::Output {
    tokio::runtime::Builder::new_multi_thread().enable_all().build().unwrap().block_on(future)
}

weft_testkit::remote_shell_contract!(async make(), run);

#[test]
fn says_when_nothing_answers_at_the_address() {
    run(async {
        let closed = weft_testkit::closed_port();
        let port = closed.address().port().to_string();
        let target = SshTarget::parse("127.0.0.1", Some("deploy"), Some(&port)).unwrap();
        let remote = Remote { target: &target, credential: Credential::Key(OURS), host_key: None };
        let refused = SshShell::default().run(&remote, "echo hello", b"", Duration::from_secs(5)).await;
        assert!(matches!(refused, Err(RemoteError::Unreachable(_))), "{refused:?}");
    });
}

#[test]
fn gives_up_on_a_server_that_never_finishes_the_sign_in() {
    run(async {
        let (shell, server) = make().await;
        // For the sign-in alone, which never ends: how long the stand-in takes to answer at all is the machine's to say.
        let shell = SshShell { sign_in_limit: Duration::from_millis(400), ..shell };
        let remote =
            Remote { target: &server.target, credential: Credential::Password(STALLS), host_key: None };
        let asked = shell.run(&remote, "echo hello", b"", Duration::from_secs(600));
        let refused = Limit::of(Duration::from_secs(10)).wait_for(asked).await.expect("still signing in");
        let Err(RemoteError::Unreachable(why)) = refused else { panic!("{refused:?}") };
        assert!(why.contains("did not finish the sign-in"), "{why}");
    });
}

#[test]
fn never_connects_to_a_server_at_an_address_its_rule_refuses() {
    run(async {
        let (_, server) = make().await;
        let listening = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
        listening.set_nonblocking(true).unwrap();
        let port = listening.local_addr().unwrap().port().to_string();
        let shell = SshShell::default().only_to(weft_domain::is_public);
        for host in ["127.0.0.1", "localhost"] {
            let target = SshTarget::parse(host, Some("deploy"), Some(&port)).unwrap();
            let remote = Remote { target: &target, credential: Credential::Key(&server.key), host_key: None };
            let refused = shell.run(&remote, "echo hello", b"", Duration::from_secs(5)).await;
            let Err(RemoteError::Unreachable(why)) = refused else { panic!("{host}: {refused:?}") };
            assert!(why.contains("not at a public address"), "{why}");
        }
        let accepted = listening.accept();
        assert!(accepted.as_ref().is_err_and(|e| e.kind() == std::io::ErrorKind::WouldBlock), "{accepted:?}");
        // The same server is reached by a shell whose rule accepts it.
        let remote =
            Remote { target: &server.target, credential: Credential::Key(&server.key), host_key: None };
        let ran = SshShell::default()
            .only_to(|_| true)
            .run(&remote, "echo hello", b"", Duration::from_secs(5))
            .await;
        assert_eq!(ran.unwrap().status, Some(0));
    });
}

#[test]
fn turns_the_kept_seed_back_into_the_key_whose_public_half_the_server_was_given() {
    let key = private_key(OURS).unwrap();
    let line = key.public_key().to_openssh().unwrap();
    assert!(line.starts_with("ssh-ed25519 AAAAC3NzaC1lZDI1NTE5"), "{line}");
    assert!(same_key(&format!("{line} weft@srv_1"), key.public_key()));
    assert!(private_key("not hex").is_err());
}
