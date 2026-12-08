//! The contract against a real OpenSSH server, on demand (`.github/workflows/vendors.yml`, decision 0125): what
//! the stand-in in `tests.rs` answers for, answered by sshd itself, its PAM and a real shell.
//!
//! ```sh
//! WEFT_OPENSSH_USER=weft-contract WEFT_OPENSSH_PASSWORD=... [WEFT_OPENSSH_HOST=127.0.0.1 WEFT_OPENSSH_PORT=22] \
//!   cargo nextest run -p weft-adapter-ssh --features openssh --test-threads 1 openssh
//! ```
//!
//! The server lets the user in with that password, and has a `fail` on their `PATH` that says `oops` on its
//! errors and ends with status 3 (`printf '#!/bin/sh\necho oops >&2\nexit 3\n'`). Every key a case uses is made
//! for it from the system's randomness, and each case starts by signing in with the password and writing the
//! user's `authorized_keys` afresh: the owner's key and Weft's, nothing else. The cases share that file, so they
//! take turns (`--test-threads 1`). Point it only at a server made for it: the password lets anyone who reads the
//! run's settings in.

use std::io::Read;

use weft_domain::SshTarget;
use weft_ports::{Credential, Remote, RemoteShell};
use weft_testkit::remote_shell::TestServer;

use super::*;

/// A setting the run needs, which the job names.
fn setting(name: &str) -> String {
    std::env::var(name).unwrap_or_else(|_| panic!("{name}: see this module's doc comment"))
}

/// An Ed25519 seed from the system's randomness, as the adapter reads a key: 64 hex digits.
fn fresh_seed() -> String {
    let mut seed = [0u8; 32];
    std::fs::File::open("/dev/urandom").and_then(|mut random| random.read_exact(&mut seed)).unwrap();
    seed.iter().map(|byte| format!("{byte:02x}")).collect()
}

fn public_line(seed: &str, comment: &str) -> String {
    let key = private_key(seed).unwrap();
    format!("{} {comment}", key.public_key().to_openssh().unwrap())
}

async fn make() -> (SshShell, TestServer) {
    let host = std::env::var("WEFT_OPENSSH_HOST").unwrap_or_else(|_| "127.0.0.1".to_owned());
    let port = std::env::var("WEFT_OPENSSH_PORT").unwrap_or_else(|_| "22".to_owned());
    let target = SshTarget::parse(&host, Some(&setting("WEFT_OPENSSH_USER")), Some(&port)).unwrap();
    let (ours, own, fresh) = (fresh_seed(), fresh_seed(), fresh_seed());
    let other_host = private_key(&fresh_seed()).unwrap().public_key().to_openssh().unwrap();
    let server = TestServer {
        target,
        key: ours.clone(),
        stranger: fresh_seed(),
        other_host_key: other_host,
        own_key: own.clone(),
        password: setting("WEFT_OPENSSH_PASSWORD"),
        fresh_key: fresh.clone(),
        fresh_line: public_line(&fresh, "weft@srv_1"),
    };
    let shell = SshShell::default();
    let keys = format!("{}\n{}\n", public_line(&own, "owner@laptop"), public_line(&ours, "weft@srv_1"));
    let password =
        Remote { target: &server.target, credential: Credential::Password(&server.password), host_key: None };
    let reset = "umask 077 && mkdir -p ~/.ssh && cat > ~/.ssh/authorized_keys";
    let ran = shell.run(&password, reset, keys.as_bytes(), Duration::from_secs(20)).await.unwrap();
    assert_eq!(ran.status, Some(0), "{}", String::from_utf8_lossy(&ran.stderr));
    (shell, server)
}

fn run<F: std::future::Future>(future: F) -> F::Output {
    tokio::runtime::Builder::new_multi_thread().enable_all().build().unwrap().block_on(future)
}

weft_testkit::remote_shell_contract!(async make(), run);
