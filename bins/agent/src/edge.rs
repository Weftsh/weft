//! The server's part in its team's edge (decision 0086). The agent is not root, so it cannot add the edge address to
//! the server: it writes the address its routing table gives it to `<data>/edge/addresses`, and a unit the install
//! script made as root (`weft-edge.path`, which starts `weft-edge.service`) adds it to the server and takes away any
//! address it added that the file no longer lists. In every call the agent says whether that unit is installed,
//! whether the router beside it still answers, and which edge address that router passes for.

use core::net::IpAddr;
use std::path::Path;

use weft_contracts::{EdgeRole, RouterLoad};
use weft_domain::SaidVersion;

/// The program `weft-edge.service` runs, which the install script puts here: the sign that the unit is installed.
pub(crate) const TOOL: &str = "/usr/local/lib/weft/edge-addresses";

/// How long the router may go without writing its load report, which it writes every second, before it counts as
/// stopped.
const ROUTER_QUIET_MS: u64 = 15_000;

/// Whether the router beside the agent in `data_dir` has stopped answering at `now_ms`: neither its last load report
/// nor the agent's own start (`started_ms`) is within 15 s. A router started with the agent, as at boot, has that
/// long to write its first report before it counts as down.
pub(crate) fn router_down(data_dir: &Path, started_ms: u64, now_ms: u64) -> bool {
    let seen = last_report(data_dir).map_or(0, |load| load.at).max(started_ms);
    now_ms.saturating_sub(seen) > ROUTER_QUIET_MS
}

/// The release of the router beside the agent in `data_dir`, as its last report says (decision 0115): one that could not
/// move to the agent's release reports on by its own.
pub(crate) fn router_version(data_dir: &Path) -> Option<SaidVersion> {
    last_report(data_dir)?.version
}

fn last_report(data_dir: &Path) -> Option<RouterLoad> {
    serde_json::from_slice(&std::fs::read(data_dir.join("load.json")).ok()?).ok()
}

/// Whether the unit that adds an edge address to the server is installed, its program at `tool`.
pub(crate) fn ready(tool: &Path) -> bool {
    tool.is_file()
}

/// The edge address in the routing table last written for the router beside the agent in `data_dir`: none while that has
/// no part in the edge. It is read from the file the router serves by, so it is right after a restart, and never of a
/// table that could not be written.
pub(crate) fn passes_for(data_dir: &Path) -> Option<IpAddr> {
    Some(crate::last_routes(data_dir)?.edge?.address)
}

/// Writes `<data>/edge/addresses` for `role`, its address on a line or nothing, when that is not what it holds. It
/// is made beside the folder and moved in whole, so the unit, which watches the folder, reads it once per change.
pub(crate) fn write_addresses(data_dir: &Path, role: Option<&EdgeRole>) {
    let folder = data_dir.join("edge");
    let wanted = role.map(|role| format!("{}\n", role.address)).unwrap_or_default();
    if std::fs::read_to_string(folder.join("addresses")).is_ok_and(|held| held == wanted) {
        return;
    }
    let temp = data_dir.join(".edge-addresses.tmp");
    let written = std::fs::create_dir_all(&folder)
        .and_then(|()| std::fs::write(&temp, &wanted))
        .and_then(|()| std::fs::rename(&temp, folder.join("addresses")));
    if let Err(error) = written {
        tracing::warn!(%error, "cannot write the edge addresses for this server to hold, trying again next turn");
    }
}

#[cfg(test)]
mod tests {
    use weft_testkit::TempDir;

    use super::*;

    fn role(address: [u8; 4]) -> EdgeRole {
        EdgeRole { address: core::net::IpAddr::from(address), passes: Vec::new() }
    }

    fn held(dir: &TempDir) -> String {
        std::fs::read_to_string(dir.path().join("edge/addresses")).unwrap()
    }

    /// Its router could not move to the agent's release, and says so in every report: the agent passes it on, and says
    /// nothing for a router of a release that does not say, or whose report it cannot read.
    #[test]
    fn says_the_release_its_router_last_said_it_is() {
        let dir = TempDir::new("agent-router-version");
        for (report, said) in [
            (r#"{"generation": 1, "at": 1000000, "version": "0.1.8"}"#, Some("0.1.8")),
            (r#"{"generation": 1, "at": 1000000}"#, None),
            ("half a rep", None),
        ] {
            std::fs::write(dir.path().join("load.json"), report).unwrap();
            assert_eq!(router_version(dir.path()).as_deref(), said, "{report}");
        }
    }

    #[test]
    fn writes_the_address_an_edge_server_holds_and_nothing_once_it_holds_none() {
        let dir = TempDir::new("edge");
        write_addresses(dir.path(), Some(&role([95, 217, 0, 50])));
        assert_eq!(held(&dir), "95.217.0.50\n");
        write_addresses(dir.path(), None);
        assert_eq!(held(&dir), "", "the unit takes the address away");
        assert!(!dir.path().join(".edge-addresses.tmp").exists(), "moved in whole");
    }

    #[test]
    fn leaves_the_file_alone_when_it_already_says_so() {
        let dir = TempDir::new("edge");
        write_addresses(dir.path(), Some(&role([95, 217, 0, 50])));
        let file = dir.path().join("edge/addresses");
        let inode = |path: &Path| std::os::unix::fs::MetadataExt::ino(&std::fs::metadata(path).unwrap());
        let before = inode(&file);
        write_addresses(dir.path(), Some(&role([95, 217, 0, 50])));
        assert_eq!(inode(&file), before, "not written again, so the unit is not started again");
    }

    #[test]
    fn says_the_router_is_down_once_its_load_report_is_fifteen_seconds_old() {
        let dir = TempDir::new("edge");
        let load = RouterLoad { at: 1_000_000, ..RouterLoad::default() };
        std::fs::write(dir.path().join("load.json"), serde_json::to_vec(&load).unwrap()).unwrap();
        assert!(!router_down(dir.path(), 0, 1_015_000));
        assert!(router_down(dir.path(), 0, 1_015_001));
    }

    #[test]
    fn gives_a_router_started_with_the_agent_fifteen_seconds_to_write_its_first_report() {
        let dir = TempDir::new("edge");
        assert!(!router_down(dir.path(), 1_000_000, 1_000_100), "the agent has only just started");
        assert!(!router_down(dir.path(), 1_000_000, 1_015_000));
        assert!(
            router_down(dir.path(), 1_000_000, 1_015_001),
            "no router has answered since the agent started"
        );
        let stale = RouterLoad { at: 900_000, ..RouterLoad::default() };
        std::fs::write(dir.path().join("load.json"), serde_json::to_vec(&stale).unwrap()).unwrap();
        assert!(
            !router_down(dir.path(), 1_000_000, 1_000_100),
            "a report from before the agent's start waits too"
        );
    }

    #[test]
    fn is_ready_only_where_the_units_program_is() {
        let dir = TempDir::new("edge");
        let tool = dir.path().join("edge-addresses");
        assert!(!ready(&tool));
        std::fs::write(&tool, "#!/bin/sh\n").unwrap();
        assert!(ready(&tool));
    }
}
