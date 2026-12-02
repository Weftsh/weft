//! The `RemoteShell` contract: `weft_testkit::remote_shell_contract!(async make(), run)`, where `make` gives
//! `(shell, server)`: a server reachable at `server.target` that accepts `server.key` for that user, not
//! `server.stranger`, and answers commands as [`answer`] does.

use std::time::Duration;

use weft_domain::SshTarget;
use weft_ports::{Remote, RemoteError, RemoteShell};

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
}

/// How the server under test answers: what every adapter's stand-in server runs.
pub fn answer(command: &str, stdin: &[u8]) -> (u32, Vec<u8>, Vec<u8>) {
    match command {
        "echo hello" => (0, b"hello\n".to_vec(), Vec::new()),
        "cat" => (0, stdin.to_vec(), Vec::new()),
        "fail" => (3, Vec::new(), b"oops\n".to_vec()),
        other => (127, Vec::new(), format!("{other}: not found\n").into_bytes()),
    }
}

const LIMIT: Duration = Duration::from_secs(20);

fn remote(server: &TestServer) -> Remote<'_> {
    Remote { target: &server.target, private_key: &server.key, host_key: None }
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
    let stranger = Remote { private_key: &server.stranger, ..remote(server) };
    let refused = shell.run(&stranger, "echo hello", b"", LIMIT).await;
    assert!(matches!(refused, Err(RemoteError::KeyRefused(_))), "{refused:?}");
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
                holds_to_the_host_key_it_saw_first,
                refuses_a_key_the_server_does_not_accept);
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
