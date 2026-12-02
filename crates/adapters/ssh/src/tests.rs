//! The adapter against an SSH server in this process (russh's own), which answers as the contract's server
//! does: no test reaches a real machine.

use russh::keys::ssh_key::public::KeyData;
use russh::server::{self, Auth, Msg, Session, VerifiedPublicKey};
use russh::{Channel, ChannelId};
use weft_domain::SshTarget;
use weft_testkit::remote_shell::{TestServer, answer};

use super::*;

const OURS: &str = "0101010101010101010101010101010101010101010101010101010101010101";
const THEIRS: &str = "0202020202020202020202020202020202020202020202020202020202020202";
const HOST: &str = "0303030303030303030303030303030303030303030303030303030303030303";
const OTHER_HOST: &str = "0404040404040404040404040404040404040404040404040404040404040404";

fn public(seed: &str) -> PublicKey {
    private_key(seed).unwrap().public_key().clone()
}

/// One client's connection: the user `deploy` with `accepted`, and the command and input of its channel.
struct Stand {
    accepted: KeyData,
    command: String,
    stdin: Vec<u8>,
}

impl server::Handler for Stand {
    type Error = russh::Error;

    async fn auth_publickey(&mut self, user: &str, key: VerifiedPublicKey<'_>) -> Result<Auth, Self::Error> {
        let ours = user == "deploy" && *key.public_key.key_data() == self.accepted;
        Ok(if ours { Auth::Accept } else { Auth::reject() })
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
        let (status, stdout, stderr) = answer(&self.command, &self.stdin);
        if !stdout.is_empty() {
            session.data(channel, stdout)?;
        }
        if !stderr.is_empty() {
            session.extended_data(channel, 1, stderr)?;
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
    let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let port = listener.local_addr().unwrap().port().to_string();
    tokio::spawn(async move {
        while let Ok((stream, _)) = listener.accept().await {
            let stand = Stand {
                accepted: public(OURS).key_data().clone(),
                command: String::new(),
                stdin: Vec::new(),
            };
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
    };
    (SshShell, server)
}

fn run<F: std::future::Future>(future: F) -> F::Output {
    tokio::runtime::Builder::new_multi_thread().enable_all().build().unwrap().block_on(future)
}

weft_testkit::remote_shell_contract!(async make(), run);

#[test]
fn says_when_nothing_answers_at_the_address() {
    run(async {
        let free = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
        let port = free.local_addr().unwrap().port().to_string();
        drop(free);
        let target = SshTarget::parse("127.0.0.1", Some("deploy"), Some(&port)).unwrap();
        let remote = Remote { target: &target, private_key: OURS, host_key: None };
        let refused = SshShell.run(&remote, "echo hello", b"", Duration::from_secs(5)).await;
        assert!(matches!(refused, Err(RemoteError::Unreachable(_))), "{refused:?}");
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
