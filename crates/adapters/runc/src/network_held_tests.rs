//! What is said of a pasta that makes no network, with `sh` in its place.

use std::os::fd::AsFd;

use weft_testkit::told_when_stopped;

use super::*;

/// What `held` says of `script`, run as pasta is and given `limit`. A `sleep` it starts would be the holder, so a
/// script that hangs becomes one instead.
fn never_held(script: &str, limit: Duration) -> String {
    let errors = Errors::make().unwrap();
    let mut pasta = Command::new("sh");
    pasta.args(["-c", script]).stdin(Stdio::null()).stdout(Stdio::null()).stderr(errors.file().unwrap());
    let mut pasta = std::os::unix::process::CommandExt::process_group(&mut pasta, 0).spawn().unwrap();
    let said = held(&mut pasta, &errors, limit).unwrap_err();
    drop(weft_os::wait_within(&mut pasta, Duration::ZERO));
    said
}

#[test]
fn a_network_not_made_in_time_is_told_with_what_pasta_had_said() {
    let script =
        "echo 'Failed to open /dev/net/tun' >&2; echo 'Failed to set up tap device' >&2; exec sleep 60";
    let lines = "Failed to open /dev/net/tun\nFailed to set up tap device";
    // What failed is its last line too, the only one a list of failures shows.
    let told = format!("pasta never made its network: {lines}\npasta never made its network");
    told_when_stopped(|limit| never_held(script, limit), |_| told.clone());
    told_when_stopped(
        |limit| never_held("exec sleep 60", limit),
        |_| "pasta never made its network".to_owned(),
    );
}

#[test]
fn a_pasta_that_ends_is_told_with_what_it_said() {
    let said = never_held("echo 'No such option' >&2; exit 1", QUICK);
    assert_eq!(said, "pasta could not make its network (exit status: 1): No such option");
}

/// A server with a neighbour that comes and goes all the while, in a network of its own: this thread is in it for as
/// long as this is kept, and what it starts.
struct RestlessServer {
    neighbours: Child,
    before: std::fs::File,
}

/// One link with an address and a way out through it, then the neighbour: some 4,000 changes, a pause, and again, so that
/// about a third of the pastas started meanwhile meet one. `sh` says when the link is there.
const RESTLESS: &str =
    "set -e; ip link set lo up; ip link add out type veth peer name far; ip link set far up
ip link set out up; ip address add 198.51.100.1/24 dev out; ip route add default via 198.51.100.2; echo there
while :; do
  i=0
  while [ $i -lt 2000 ]; do
    echo 'neigh replace 198.51.100.7 lladdr 02:00:00:00:00:01 dev out'; echo 'neigh del 198.51.100.7 dev out'
    i=$((i+1))
  done
  sleep 0.05
done | ip -batch -";

impl RestlessServer {
    fn enter() -> Self {
        let mut unshare = Command::new("unshare");
        unshare.args(["--net", "--", "sh", "-c", RESTLESS]).stdout(Stdio::piped());
        let mut neighbours =
            std::os::unix::process::CommandExt::process_group(&mut unshare, 0).spawn().unwrap();
        let mut said = String::new();
        std::io::BufRead::read_line(
            &mut std::io::BufReader::new(neighbours.stdout.take().unwrap()),
            &mut said,
        )
        .unwrap();
        assert_eq!(said, "there\n", "a network with a link in it, which takes root and `ip`");
        let before = std::fs::File::open("/proc/thread-self/ns/net").unwrap();
        let its = std::fs::File::open(format!("/proc/{}/ns/net", neighbours.id())).unwrap();
        into(&its);
        Self { neighbours, before }
    }
}

impl Drop for RestlessServer {
    fn drop(&mut self) {
        into(&self.before);
        drop(weft_os::wait_within(&mut self.neighbours, Duration::ZERO));
    }
}

/// Moves this thread, and what it starts from now on, into a network.
fn into(network: &std::fs::File) {
    use rustix::thread::{LinkNameSpaceType, move_into_link_name_space};
    move_into_link_name_space(network.as_fd(), Some(LinkNameSpaceType::Network)).unwrap();
}

/// pasta ends when a neighbour of the server's changes as it reads them (#2289): "netlink: Unexpected sequence
/// number". The app starts all the same, and on the same port each time.
#[test]
fn a_network_is_made_though_the_servers_neighbours_change_all_the_while() {
    let dir = weft_testkit::TempDir::new("restless");
    let forwards = Forwards { inward: Some((34_567, 80)), ..Forwards::default() };
    let _server = RestlessServer::enter();
    for time in 1..=20 {
        let made = connect(dir.path(), (100_123, 100_123), true, &forwards);
        assert!(made.is_ok(), "time {time}: {made:?}");
        assert!(joined(dir.path()));
        disconnect(dir.path());
    }
}
