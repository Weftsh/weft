//! The `RemoteShell` contract: `weft_testkit::remote_shell_contract!(async make(), run)`, where `make` gives
//! `(shell, server)`: a server reachable at `server.target` that accepts `server.key` and `server.own_key` for that
//! user, and `server.password`, not `server.stranger` or `server.fresh_key`, whose `authorized_keys` changes as a
//! key edit's script says, and which answers other commands as [`answer`] does, running [`OUTLASTS`] on past any wait.

use std::time::Duration;

use weft_domain::SshTarget;
use weft_ports::{Credential, KeyEdit, MOST_SAID, Remote, RemoteError, RemoteShell};

/// The server a contract case talks to.
#[derive(Debug, Clone)]
pub struct TestServer {
    pub target: SshTarget,
    /// A private key the server accepts for `target.user`.
    pub key: String,
    /// A private key it does not.
    pub stranger: String,
    /// A well-formed host key that is not the server's.
    pub other_host_key: String,
    /// The private key of the server's owner, which it accepts too: no edit of Weft's may remove it.
    pub own_key: String,
    /// A password the server accepts for `target.user`.
    pub password: String,
    /// A private key the server does not accept until its public line, `fresh_line`, is added.
    pub fresh_key: String,
    pub fresh_line: String,
}

/// A command that says `started` and then runs for longer than any case waits, as `sh` runs it.
pub const OUTLASTS: &str = "echo started; exec sleep 30";

/// A command that says `y` for ever, as `sh` runs it: a server its owner wrote may say anything.
pub const FLOODS: &str = "yes";

/// How the server under test answers: what every adapter's stand-in server runs. For [`OUTLASTS`], what it says
/// before it outlasts the wait; for [`FLOODS`], well past the most that is listened to.
pub fn answer(command: &str, stdin: &[u8]) -> (u32, Vec<u8>, Vec<u8>) {
    match command {
        "echo hello" => (0, b"hello\n".to_vec(), Vec::new()),
        OUTLASTS => (0, b"started\n".to_vec(), Vec::new()),
        FLOODS => (0, b"y\n".repeat(2 * MOST_SAID), Vec::new()),
        "cat" => (0, stdin.to_vec(), Vec::new()),
        "fail" => (3, Vec::new(), b"oops\n".to_vec()),
        other => (127, Vec::new(), format!("{other}: not found\n").into_bytes()),
    }
}

const LIMIT: Duration = Duration::from_secs(20);

fn remote(server: &TestServer) -> Remote<'_> {
    Remote { target: &server.target, credential: Credential::Key(&server.key), host_key: None }
}

fn with<'a>(server: &'a TestServer, credential: Credential<'a>) -> Remote<'a> {
    Remote { credential, ..remote(server) }
}

/// Whether the server lets `credential` in.
async fn admits(shell: &impl RemoteShell, server: &TestServer, credential: Credential<'_>) -> bool {
    match shell.run(&with(server, credential), "echo hello", b"", LIMIT).await {
        Ok(ran) => ran.status == Some(0),
        Err(RemoteError::KeyRefused(_) | RemoteError::PasswordRefused(_)) => false,
        Err(other) => panic!("{other}"),
    }
}

pub async fn runs_a_command_and_returns_its_output_and_status(shell: &impl RemoteShell, server: &TestServer) {
    let ran = shell.run(&remote(server), "echo hello", b"", LIMIT).await.unwrap();
    assert_eq!((ran.status, ran.stdout.as_slice()), (Some(0), b"hello\n".as_slice()));
    assert!(ran.stderr.is_empty());
    assert!(ran.host_key.starts_with("ssh-"), "{}", ran.host_key);
}

pub async fn feeds_standard_input_whole(shell: &impl RemoteShell, server: &TestServer) {
    let script: Vec<u8> = (0..64 * 1024).map(|i| b"abcdefghij\n"[i % 11]).collect();
    let ran = shell.run(&remote(server), "cat", &script, LIMIT).await.unwrap();
    assert_eq!(ran.status, Some(0));
    assert!(ran.stdout == script, "{} bytes back of {}", ran.stdout.len(), script.len());
}

pub async fn returns_a_failing_status_and_what_it_said(shell: &impl RemoteShell, server: &TestServer) {
    let ran = shell.run(&remote(server), "fail", b"", LIMIT).await.unwrap();
    assert_eq!((ran.status, ran.stderr.as_slice()), (Some(3), b"oops\n".as_slice()));
}

pub async fn stops_waiting_at_its_limit_and_keeps_what_the_command_had_said(
    shell: &impl RemoteShell,
    server: &TestServer,
) {
    let started = std::time::Instant::now();
    let ran = shell.run(&remote(server), OUTLASTS, b"", Duration::from_secs(2)).await;
    assert_eq!(ran, Err(RemoteError::TimedOut { seconds: 2, said: b"started\n".to_vec() }));
    assert!(started.elapsed() < Duration::from_secs(15), "waited {:?} for a limit of 2 s", started.elapsed());
}

pub async fn stops_listening_to_a_command_that_says_too_much_and_keeps_the_start_of_it(
    shell: &impl RemoteShell,
    server: &TestServer,
) {
    let started = std::time::Instant::now();
    let ran = shell.run(&remote(server), FLOODS, b"", LIMIT).await;
    let said = match ran {
        Err(RemoteError::SaidTooMuch { said }) => said,
        Err(other) => panic!("{other}"),
        Ok(ran) => panic!("listened to all {} bytes", ran.stdout.len()),
    };
    assert!(!said.is_empty() && said.len() <= MOST_SAID, "kept {} bytes", said.len());
    assert!(b"y\n".repeat(MOST_SAID).starts_with(&said), "kept something the command did not begin with");
    assert!(started.elapsed() < LIMIT, "listened for {:?}", started.elapsed());
}

pub async fn holds_to_the_host_key_it_saw_first(shell: &impl RemoteShell, server: &TestServer) {
    let first = shell.run(&remote(server), "echo hello", b"", LIMIT).await.unwrap();
    let pinned = Remote { host_key: Some(&first.host_key), ..remote(server) };
    let again = shell.run(&pinned, "echo hello", b"", LIMIT).await.unwrap();
    assert_eq!(again.host_key, first.host_key);
    let other = Remote { host_key: Some(&server.other_host_key), ..remote(server) };
    let refused = shell.run(&other, "echo hello", b"", LIMIT).await;
    assert_eq!(
        refused,
        Err(RemoteError::HostKeyChanged { expected: server.other_host_key.clone(), found: first.host_key })
    );
}

pub async fn refuses_a_key_the_server_does_not_accept(shell: &impl RemoteShell, server: &TestServer) {
    let refused = shell.run(&with(server, Credential::Key(&server.stranger)), "echo hello", b"", LIMIT).await;
    assert!(matches!(refused, Err(RemoteError::KeyRefused(_))), "{refused:?}");
}

pub async fn signs_in_with_a_password_and_refuses_a_wrong_one(shell: &impl RemoteShell, server: &TestServer) {
    let ran =
        shell.run(&with(server, Credential::Password(&server.password)), "echo hello", b"", LIMIT).await;
    assert_eq!(ran.map(|ran| ran.stdout), Ok(b"hello\n".to_vec()));
    let wrong = format!("{}-not", server.password);
    let refused = shell.run(&with(server, Credential::Password(&wrong)), "echo hello", b"", LIMIT).await;
    assert!(matches!(refused, Err(RemoteError::PasswordRefused(_))), "{refused:?}");
}

pub async fn adds_a_key_that_then_signs_in_and_drops_it_keeping_every_other(
    shell: &impl RemoteShell,
    server: &TestServer,
) {
    let fresh = Credential::Key(&server.fresh_key);
    assert!(!admits(shell, server, fresh).await, "the fresh key is let in before it is added");
    shell.edit_keys(&remote(server), KeyEdit::Add(&server.fresh_line), LIMIT).await.unwrap();
    shell.edit_keys(&remote(server), KeyEdit::Add(&server.fresh_line), LIMIT).await.unwrap();
    assert!(admits(shell, server, fresh).await, "the key added is not let in");
    // Signed in with the key it removes: the session that removes it is already open.
    shell.edit_keys(&with(server, fresh), KeyEdit::Drop(&server.fresh_line), LIMIT).await.unwrap();
    assert!(!admits(shell, server, fresh).await, "the key dropped, once added twice, is still let in");
    assert!(admits(shell, server, Credential::Key(&server.key)).await);
    assert!(admits(shell, server, Credential::Key(&server.own_key)).await, "the owner's key went");
}

pub async fn adds_a_key_signed_in_with_a_password(shell: &impl RemoteShell, server: &TestServer) {
    let password = with(server, Credential::Password(&server.password));
    shell.edit_keys(&password, KeyEdit::Add(&server.fresh_line), LIMIT).await.unwrap();
    assert!(admits(shell, server, Credential::Key(&server.fresh_key)).await);
}

pub async fn writes_no_line_that_is_not_a_plain_key(shell: &impl RemoteShell, server: &TestServer) {
    let line = format!("{}'; echo owned > ~/x; '", server.fresh_line);
    let refused = shell.edit_keys(&remote(server), KeyEdit::Add(&line), LIMIT).await;
    assert!(matches!(refused, Err(RemoteError::Failed(_))), "{refused:?}");
    assert!(!admits(shell, server, Credential::Key(&server.fresh_key)).await);
}

#[macro_export]
macro_rules! remote_shell_contract {
    (async $make:expr, $run:path) => {
        mod remote_shell_contract {
            #[allow(unused_imports)]
            use super::*;
            $crate::__remote_shell_cases!($make, $run;
                runs_a_command_and_returns_its_output_and_status,
                feeds_standard_input_whole,
                returns_a_failing_status_and_what_it_said,
                stops_waiting_at_its_limit_and_keeps_what_the_command_had_said,
                stops_listening_to_a_command_that_says_too_much_and_keeps_the_start_of_it,
                holds_to_the_host_key_it_saw_first,
                refuses_a_key_the_server_does_not_accept,
                signs_in_with_a_password_and_refuses_a_wrong_one,
                adds_a_key_that_then_signs_in_and_drops_it_keeping_every_other,
                adds_a_key_signed_in_with_a_password,
                writes_no_line_that_is_not_a_plain_key);
        }
    };
}

#[doc(hidden)]
#[macro_export]
macro_rules! __remote_shell_cases {
    ($make:expr, $run:path; $($case:ident),+) => {
        $(
            #[test]
            fn $case() {
                $run(async {
                    let (shell, server) = $make.await;
                    $crate::remote_shell::$case(&shell, &server).await;
                });
            }
        )+
    };
}
