use std::os::unix::fs::PermissionsExt as _;
use std::path::Path;
use std::process::Command;

use weft_testkit::TempDir;

use super::EDGE_ADDRESSES;

/// A server whose `ip` is a stand-in: `dev` is the interface of its default route (none when empty), and each line
/// of `held` an address already on it, with its label.
struct Server {
    dir: TempDir,
}

impl Server {
    fn new(dev: &str, held: &[(&str, &str)]) -> Self {
        let dir = TempDir::new("edge-addresses");
        let state: String = held.iter().map(|(address, label)| format!("{address} {label}\n")).collect();
        std::fs::write(dir.path().join("state"), state).unwrap();
        let route = if dev.is_empty() {
            String::new()
        } else {
            format!("default via 172.31.1.1 dev {dev} proto dhcp")
        };
        // The stand-in keeps "address label" lines, and answers as `ip` does for the calls the script makes.
        let ip = format!(
            r#"#!/bin/sh
state="{state}"
case "$*" in
  "-4 route show default") [ -n "{route}" ] && echo "{route}" ;;
  "-4 -o addr show dev "*" label "*) label="$8"
    while read -r address held_label; do
      [ "$held_label" = "$label" ] && echo "2: $6    inet $address/32 scope global $held_label\       valid_lft forever"
    done < "$state" ;;
  "addr add "*) echo "${{3%/32}} $7" >> "$state" ;;
  "addr del "*) grep -v "^${{3%/32}} " "$state" > "$state.new"; mv "$state.new" "$state" ;;
  *) echo "unexpected: ip $*" >&2; exit 2 ;;
esac
"#,
            state = dir.path().join("state").display(),
        );
        let stand_in = dir.path().join("ip");
        std::fs::write(&stand_in, ip).unwrap();
        std::fs::set_permissions(&stand_in, std::fs::Permissions::from_mode(0o755)).unwrap();
        Self { dir }
    }

    /// Runs the script on a list file holding `listed` (no file at all for `None`): its exit code and what it said.
    fn run(&self, listed: Option<&str>) -> (i32, String) {
        let list = self.dir.path().join("addresses");
        let _ = std::fs::remove_file(&list);
        if let Some(listed) = listed {
            std::fs::write(&list, listed).unwrap();
        }
        let path = format!("{}:/usr/bin:/bin", self.dir.path().display());
        let out = Command::new("/bin/sh")
            .args(["-c", EDGE_ADDRESSES, "edge-addresses"])
            .arg(&list)
            .env_clear()
            .env("PATH", path)
            .output()
            .unwrap();
        let said =
            format!("{}{}", String::from_utf8_lossy(&out.stdout), String::from_utf8_lossy(&out.stderr));
        (out.status.code().unwrap(), said)
    }

    /// What is on the server now: "address label" lines, sorted.
    fn held(&self) -> Vec<String> {
        let mut lines: Vec<String> =
            read(&self.dir.path().join("state")).lines().map(str::to_owned).collect();
        lines.sort();
        lines
    }
}

fn read(path: &Path) -> String {
    std::fs::read_to_string(path).unwrap()
}

#[test]
fn adds_the_listed_address_as_weft_s_on_the_default_route_s_interface() {
    let server = Server::new("eth0", &[("10.0.0.2", "eth0")]);
    let (code, said) = server.run(Some("95.217.0.50\n"));
    assert_eq!((code, said.trim()), (0, "added 95.217.0.50 to eth0"));
    assert_eq!(server.held(), ["10.0.0.2 eth0", "95.217.0.50 eth0:weft"]);
    assert_eq!(server.run(Some("95.217.0.50\n")), (0, String::new()), "added once");
    assert_eq!(server.held(), ["10.0.0.2 eth0", "95.217.0.50 eth0:weft"]);
}

#[test]
fn takes_off_only_the_addresses_it_added_that_are_no_longer_listed() {
    let server = Server::new("enp1s0", &[("10.0.0.2", "enp1s0"), ("95.217.0.50", "enp1s0:weft")]);
    let (code, said) = server.run(Some("95.217.0.51\n"));
    assert_eq!(code, 0, "{said}");
    assert_eq!(
        said.lines().collect::<Vec<_>>(),
        ["took 95.217.0.50 off enp1s0", "added 95.217.0.51 to enp1s0"]
    );
    assert_eq!(server.held(), ["10.0.0.2 enp1s0", "95.217.0.51 enp1s0:weft"]);
    assert_eq!(server.run(Some("")).0, 0);
    assert_eq!(server.held(), ["10.0.0.2 enp1s0"], "an empty list takes Weft's off, and nothing else");
}

#[test]
fn a_missing_list_takes_every_address_of_weft_s_off() {
    let server = Server::new("eth0", &[("10.0.0.2", "eth0"), ("95.217.0.50", "eth0:weft")]);
    assert_eq!(server.run(None), (0, "took 95.217.0.50 off eth0\n".to_owned()));
    assert_eq!(server.held(), ["10.0.0.2 eth0"]);
}

#[test]
fn reads_only_ipv4_addresses_from_the_list() {
    let server = Server::new("eth0", &[]);
    assert_eq!(server.run(Some("2a01:4f8::1\n95.217.0.50; reboot\n95.217.0.52\n")).0, 0);
    assert_eq!(server.held(), ["95.217.0.52 eth0:weft"]);
}

#[test]
fn adds_nothing_without_a_default_route_or_room_for_its_label() {
    let routeless = Server::new("", &[]);
    let (code, said) = routeless.run(Some("95.217.0.50\n"));
    assert_eq!((code, said.trim()), (0, "this server has no default route: no edge address is added"));
    assert!(routeless.held().is_empty());
    let long = Server::new("enx0123456789ab", &[]);
    let (code, said) = long.run(Some("95.217.0.50\n"));
    assert_eq!(code, 1, "{said}");
    assert!(said.contains("leaves no room for the label enx0123456789ab:weft"), "{said}");
    assert!(long.held().is_empty());
}
