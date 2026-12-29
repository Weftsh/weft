//! `ssh-keys-only.feature`: the command root runs on a connected server, with the server's files in a folder and
//! stand-ins for its programs (decision 2034).

use std::time::Duration;

use cucumber::{given, then, when};
use weft_agent::ssh_keys_only::{Answer, SshKeysOnly};
use weft_testkit::ssh_server::{OWNERS_KEY, OWNERS_PRINT, SshServer, WEFTS_KEY, WEFTS_PRINT};

use crate::world::{Outcome, Weft};

#[given(expr = "a connected server where only Weft's key has signed in this week")]
fn only_wefts_key(world: &mut Weft) {
    let server = SshServer::connected();
    // The owner's key is there too, and nobody has used it: nothing says that it works.
    server.write("home/deploy/.ssh/authorized_keys", &format!("{OWNERS_KEY} me@laptop\n{WEFTS_KEY}\n"));
    server.signed_in("deploy", WEFTS_PRINT, Duration::from_secs(3600));
    world.ssh_server = Some(server);
}

#[given(expr = "a connected server where the owner's key has signed in this week")]
fn the_owners_key(world: &mut Weft) {
    let server = SshServer::connected();
    server.write("home/deploy/.ssh/authorized_keys", &format!("{OWNERS_KEY} me@laptop\n{WEFTS_KEY}\n"));
    server.signed_in("deploy", OWNERS_PRINT, Duration::from_secs(3600));
    world.ssh_server = Some(server);
}

#[given(expr = "a connected server where the owner's key signed in this week and is commented out since")]
fn the_owners_key_put_out_of_use(world: &mut Weft) {
    let server = SshServer::connected();
    server.write("home/deploy/.ssh/authorized_keys", &format!("# {OWNERS_KEY} me@laptop\n{WEFTS_KEY}\n"));
    server.signed_in("deploy", OWNERS_PRINT, Duration::from_secs(3600));
    world.ssh_server = Some(server);
}

#[given(expr = "a connected server whose accounts were changed after the owner's key signed in this week")]
fn accounts_changed_since(world: &mut Weft) {
    let server = SshServer::connected();
    server.write("home/deploy/.ssh/authorized_keys", &format!("{OWNERS_KEY} me@laptop\n{WEFTS_KEY}\n"));
    // Its files are a day old.
    server.signed_in("deploy", OWNERS_PRINT, Duration::from_secs(2 * 24 * 3600));
    world.ssh_server = Some(server);
}

#[given(regex = r"^root there ran `weft-ssh-keys-only (\w+)`$")]
#[when(regex = r"^root there runs `weft-ssh-keys-only (\w+)`$")]
fn root_runs(world: &mut Weft, word: String) {
    let answer = answer(world, &word);
    let (stdout, stderr) =
        if answer.code == 0 { (answer.said, String::new()) } else { (String::new(), answer.said) };
    world.last = Some(Outcome { code: answer.code, stdout, stderr });
}

fn answer(world: &Weft, word: &str) -> Answer {
    let server = world.ssh_server.as_ref().expect("no server was connected");
    SshKeysOnly::under(server.root(), &server.programs()).answer(&[word], true, server.now())
}

#[then("it is refused, and says to sign in once with a key of one's own")]
fn refused(world: &mut Weft) {
    let last = world.last.as_ref().unwrap();
    assert_eq!(last.code, 1, "{last:?}");
    assert!(
        last.stderr.contains("Weft's own key") && last.stderr.contains("Sign in with it once"),
        "{last:?}"
    );
}

#[then("it says that SSH passwords are off, and to try a second connection before closing this one")]
fn turned_off(world: &mut Weft) {
    let last = world.last.as_ref().unwrap();
    assert_eq!(last.code, 0, "{last:?}");
    for words in ["SSH passwords are off", "Keep this connection open, and try a second one now"] {
        assert!(last.stdout.contains(words), "{last:?}");
    }
}

#[then(regex = r"^that server (still takes|takes no) SSH passwords$")]
fn takes_passwords(world: &mut Weft, takes: String) {
    let is = if takes == "takes no" { "off" } else { "on" };
    let said = answer(world, "status").said;
    assert!(said.starts_with(&format!("SSH passwords are {is}")), "{said}");
}
