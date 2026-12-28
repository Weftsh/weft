//! weft.sh shows what `weft servers list` printed, kept as text (`web/site/src/data/servers-list.txt`). This prints the
//! servers in it again from the figures it shows, so that a change of the command's words asks for a new capture.

use serde_json::json;
use weft_contracts::ServerView;
use weft_domain::Room;

use crate::tables::servers;

const CAPTURED: &str = include_str!("../../../web/site/src/data/servers-list.txt");
const NOW: u64 = 1_800_000_000_000;

/// The server that `row` and the line `under` it show: its memory, what is free of it for any app, its
/// hygiene, and whether Weft gave its SSH key up.
fn shown(row: &str, under: &str) -> ServerView {
    let [id, version, status, ago, "ago", address, memory, "MB", host] =
        row.split_whitespace().collect::<Vec<_>>()[..]
    else {
        panic!("not a row of a server called seconds ago: {row}")
    };
    let seconds: u64 = ago.strip_suffix('s').unwrap().parse().unwrap();
    let (reserved, total) = memory.split_once('/').unwrap();
    let (reserved, total): (u64, u64) = (reserved.parse().unwrap(), total.parse().unwrap());
    let room = Room::left(total, reserved);
    let said = || under.trim_start().split("; ");
    let hygiene = said().find_map(|part| part.strip_prefix("hygiene ")).unwrap();
    let (standing, summary) = hygiene.split_once(": ").unwrap();
    let ssh_key = said().any(|part| part == "no SSH key").then_some("revoked");
    serde_json::from_value(json!({
        "id": id, "agent_version": version, "status": status, "host": host, "address": address,
        "first_seen": NOW, "last_seen": NOW - seconds * 1000, "memory_mb": total, "reserved_mb": reserved,
        "labels": ["build", "preview", "prod"], "ssh_key": ssh_key,
        "room": {
            "productions": room.productions, "previews": room.previews, "free_mb": room.free_mb, "takes_memory": true
        },
        // The last three are not in the list: `server-hygiene.txt` shows them.
        "hygiene": {
            "checked_at": NOW, "standing": standing, "summary": summary,
            "reboot_required": false, "unattended_upgrades": "active", "version_drift": false
        },
    }))
    .unwrap()
}

#[test]
fn the_servers_weft_sh_shows_are_as_the_command_prints_them_today() {
    let (_, printed) = CAPTURED.split_once("$ weft servers list\n").unwrap();
    let lines: Vec<&str> = printed.lines().skip(1).collect();
    let list: Vec<ServerView> = lines.chunks(2).map(|server| shown(server[0], server[1])).collect();
    assert_eq!(list.len(), 2, "{printed}");
    assert_eq!(
        servers(&list, NOW),
        printed.trim_end(),
        "web/site/src/data/servers-list.txt is not what `weft servers list` prints today: capture it again, and \
         server-hygiene.txt with it, as their first lines say"
    );
}
