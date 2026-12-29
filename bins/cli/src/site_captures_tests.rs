//! weft.sh shows what `weft servers list` printed, kept as text (`web/site/src/data/servers-list.txt`, and
//! `server-hygiene.txt` from the same run). This prints both again from the figures of the run, so that a change of the
//! command's words asks for a new capture. No word is taken from the files: one that is no longer printed would pass.

use serde_json::{Value, json};
use weft_contracts::{HygieneView, ServerView};
use weft_domain::{HygieneBody, Room, ServerId, Timestamp};

use crate::tables::servers;

const LIST: &str = include_str!("../../../web/site/src/data/servers-list.txt");
const REPORT: &str = include_str!("../../../web/site/src/data/server-hygiene.txt");
const NOW: u64 = 1_800_000_000_000;

/// The report of the first server, which has updates and a restart waiting: the page is about what is found there, so
/// that server stands where a visitor sees it first.
fn waiting() -> Value {
    json!({
        "security_updates_pending": 2, "updates_pending": 5, "reboot_required": true,
        "unattended_upgrades": "active", "ssh_password_auth": false, "firewall_active": true, "version_drift": false,
        "disk": { "space_used_percent": 24, "files_used_percent": 1, "keeps_free_percent": 10 },
    })
}

/// The report of the second, which has every check answered well.
fn patched() -> Value {
    json!({
        "security_updates_pending": 0, "updates_pending": 0, "reboot_required": false,
        "unattended_upgrades": "active", "ssh_password_auth": false, "firewall_active": true, "version_drift": false,
        "disk": { "space_used_percent": 32, "files_used_percent": 1, "keeps_free_percent": 10 },
    })
}

/// What the control plane answers of a report with these checks, in the words of the code here.
fn judged(checks: Value, at: u64) -> HygieneView {
    let checks: HygieneBody = serde_json::from_value(checks).unwrap();
    checks.into_report(ServerId::parse("srv_a").unwrap(), Timestamp::from_millis(at)).into()
}

/// The server whose `row` is in the list: its columns are its own, and what stands under it comes from `hygiene`, its
/// memory, and Weft having given its SSH key up.
fn shown(row: &str, hygiene: &HygieneView) -> ServerView {
    let [id, version, status, ago, "ago", address, memory, "MB", host] =
        row.split_whitespace().collect::<Vec<_>>()[..]
    else {
        panic!("not a row of a server called seconds ago: {row}")
    };
    let seconds: u64 = ago.strip_suffix('s').unwrap().parse().unwrap();
    let (reserved, total) = memory.split_once('/').unwrap();
    let (reserved, total): (u64, u64) = (reserved.parse().unwrap(), total.parse().unwrap());
    let room = Room::left(total, reserved);
    serde_json::from_value(json!({
        "id": id, "agent_version": version, "status": status, "host": host, "address": address,
        "first_seen": NOW, "last_seen": NOW - seconds * 1000, "memory_mb": total, "reserved_mb": reserved,
        "labels": ["build", "preview", "prod"], "ssh_key": "revoked", "hygiene": hygiene,
        "room": {
            "productions": room.productions, "previews": room.previews, "free_mb": room.free_mb, "takes_memory": true
        },
    }))
    .unwrap()
}

#[test]
fn the_servers_weft_sh_shows_are_as_the_command_prints_them_today() {
    let (_, printed) = LIST.split_once("$ weft servers list\n").unwrap();
    let rows: Vec<&str> = printed.lines().skip(1).step_by(2).collect();
    let [first, second] = rows[..] else { panic!("not two servers: {printed}") };
    let list = [shown(first, &judged(waiting(), NOW)), shown(second, &judged(patched(), NOW))];
    assert_eq!(
        servers(&list, NOW),
        printed.trim_end(),
        "web/site/src/data/servers-list.txt is not what `weft servers list` prints today: capture it again, and \
         server-hygiene.txt with it, as their first lines say, the server with updates waiting first"
    );
}

#[test]
fn the_report_weft_sh_shows_is_as_the_command_answers_it_today() {
    let (_, answered) = REPORT.split_once("del(.cve_summary)'\n").unwrap();
    let answered: Value = serde_json::from_str(answered).unwrap();
    // When it was read, and by which release: the run's own.
    let mut checks = waiting();
    for its in ["agent_version", "target_version"] {
        checks[its] = answered[its].clone();
    }
    let today = judged(checks, answered["checked_at"].as_u64().unwrap());
    assert_eq!(
        serde_json::to_value(today).unwrap(),
        answered,
        "web/site/src/data/server-hygiene.txt is not what `weft --json servers list` answers today: capture it again, \
         and servers-list.txt with it, as their first lines say"
    );
}
