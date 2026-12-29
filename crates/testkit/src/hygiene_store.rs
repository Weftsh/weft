//! The `HygieneStore` contract: `weft_testkit::hygiene_store_contract!((store, guard))`.

use weft_domain::{
    CveSummary, DiskFloor, FreeDisk, ServerHygiene, ServerId, SshGuard, TeamId, Timestamp, UnattendedStanding,
};
use weft_ports::HygieneStore;

const HALF_FULL: FreeDisk = FreeDisk { bytes_free: 50, bytes_total: 100, files_free: 90, files_total: 100 };
const NOW: Timestamp = Timestamp::from_millis(1_796_580_000_000);

fn team(id: &str) -> TeamId {
    TeamId::parse(id).unwrap()
}

fn said(server: &str, at: Timestamp, security: Option<u32>) -> ServerHygiene {
    ServerHygiene {
        server: ServerId::parse(server).unwrap(),
        at,
        security_updates_pending: security,
        updates_pending: security.map(|n| n.saturating_add(1)),
        reboot_required: false,
        unattended_upgrades: UnattendedStanding::Active,
        ssh_password_auth: Some(false),
        ssh_guard: Some(SshGuard { on: true, blocked: 3 }),
        firewall_active: Some(true),
        tls_cert_expires_in_days: Some(60),
        disk: DiskFloor::DEFAULT.used(&HALF_FULL),
        agent_version: Some("0.1.9".into()),
        runtime_version: Some("0.1.9".into()),
        target_version: None,
        version_drift: false,
        cve_summary: Some(CveSummary { source: "none".into(), findings: 0, note: None }),
    }
}

fn sorted(mut read: Vec<ServerHygiene>) -> Vec<ServerHygiene> {
    read.sort_by(|a, b| a.server.cmp(&b.server));
    read
}

pub async fn keeps_a_servers_report_and_reads_it_back(store: &impl HygieneStore) {
    let word = said("srv_a", NOW, Some(2));
    store.record(&team("team_a"), word.clone()).await.unwrap();
    assert_eq!(store.read(&team("team_a"), NOW).await.unwrap(), [word]);
}

pub async fn keeps_a_servers_last_report_in_place_of_what_it_said_before(store: &impl HygieneStore) {
    let a = team("team_a");
    store.record(&a, said("srv_a", NOW, Some(1))).await.unwrap();
    let last = said("srv_a", Timestamp::from_millis(NOW.as_millis() + 1), Some(0));
    store.record(&a, last.clone()).await.unwrap();
    assert_eq!(store.read(&a, NOW).await.unwrap(), [last]);
}

pub async fn never_puts_an_older_report_back(store: &impl HygieneStore) {
    let a = team("team_a");
    let newer = said("srv_a", NOW, Some(0));
    store.record(&a, newer.clone()).await.unwrap();
    store.record(&a, said("srv_a", Timestamp::from_millis(NOW.as_millis() - 1), Some(9))).await.unwrap();
    assert_eq!(store.read(&a, NOW).await.unwrap(), [newer]);
}

pub async fn reads_only_the_reports_said_since(store: &impl HygieneStore) {
    let a = team("team_a");
    store.record(&a, said("srv_old", Timestamp::from_millis(NOW.as_millis() - 1), Some(1))).await.unwrap();
    let fresh = said("srv_new", NOW, Some(0));
    store.record(&a, fresh.clone()).await.unwrap();
    assert_eq!(store.read(&a, NOW).await.unwrap(), [fresh]);
}

pub async fn keeps_each_server_apart(store: &impl HygieneStore) {
    let a = team("team_a");
    let (one, two) = (said("srv_a", NOW, Some(1)), said("srv_b", NOW, Some(0)));
    store.record(&a, one.clone()).await.unwrap();
    store.record(&a, two.clone()).await.unwrap();
    assert_eq!(sorted(store.read(&a, NOW).await.unwrap()), [one, two]);
}

pub async fn keeps_teams_apart(store: &impl HygieneStore) {
    store.record(&team("team_a"), said("srv_a", NOW, Some(1))).await.unwrap();
    assert!(store.read(&team("team_b"), NOW).await.unwrap().is_empty());
}

pub async fn takes_text_whatever_a_program_put_in_it(store: &impl HygieneStore) {
    let mut word = said("srv_a", NOW, None);
    word.runtime_version = Some(crate::HOSTILE.into());
    store.record(&team("team_a"), word).await.unwrap();
    assert_eq!(store.read(&team("team_a"), NOW).await.unwrap().len(), 1);
}

/// The operator's agent token may name any server (decision 0041): a report said for a team that is not the server's
/// leaves the row the team's whose server it is.
pub async fn another_teams_server_report_does_not_take_over_the_row(store: &impl HygieneStore) {
    let (a, b) = (team("team_a"), team("team_b"));
    let later = |by: u64| Timestamp::from_millis(NOW.as_millis() + by);
    let word = said("srv_a", NOW, Some(1));
    store.record(&a, word.clone()).await.unwrap();
    store.record(&b, said("srv_a", later(1), Some(9))).await.unwrap();
    assert_eq!(store.read(&a, NOW).await.unwrap(), [word]);
    assert!(store.read(&b, NOW).await.unwrap().is_empty(), "the server is not theirs");
    let next = said("srv_a", later(2), Some(0));
    store.record(&a, next.clone()).await.unwrap();
    assert_eq!(store.read(&a, NOW).await.unwrap(), [next], "its own team's next report is kept as before");
}

/// A report that finds something is the first of its turn until one finds all well: one that could not read a check
/// ends no turn.
pub async fn says_since_when_a_server_has_needed_attention(store: &impl HygieneStore) {
    let later = |by: u64| Timestamp::from_millis(NOW.as_millis() + by);
    let reports = [
        (Some(0), None),
        (Some(2), Some(later(1))),
        (Some(3), Some(later(1))),
        (None, Some(later(1))),
        (Some(3), Some(later(1))),
        (Some(0), None),
        (None, None),
        (Some(1), Some(later(7))),
    ];
    for (turn, (security, since)) in (0..).zip(reports) {
        let word = said("srv_a", later(turn), security);
        assert_eq!(store.record(&team("team_a"), word).await.unwrap(), since, "report {turn}");
    }
}

pub async fn says_nothing_of_a_report_it_did_not_keep(store: &impl HygieneStore) {
    let later = Timestamp::from_millis(NOW.as_millis() + 1);
    assert_eq!(store.record(&team("team_a"), said("srv_a", later, Some(0))).await.unwrap(), None);
    let older = said("srv_a", NOW, Some(9));
    assert_eq!(store.record(&team("team_a"), older).await.unwrap(), None, "said before");
    let theirs = said("srv_a", later, Some(9));
    assert_eq!(store.record(&team("team_b"), theirs).await.unwrap(), None, "of another team's server");
}

#[macro_export]
macro_rules! hygiene_store_contract {
    (async $make:expr, $run:path) => {
        mod hygiene_store_contract {
            #[allow(unused_imports)]
            use super::*;
            $crate::__contract_cases!(hygiene_store; async $make, $run;
                keeps_a_servers_report_and_reads_it_back,
                keeps_a_servers_last_report_in_place_of_what_it_said_before,
                never_puts_an_older_report_back, reads_only_the_reports_said_since,
                keeps_each_server_apart, keeps_teams_apart, takes_text_whatever_a_program_put_in_it,
                another_teams_server_report_does_not_take_over_the_row,
                says_since_when_a_server_has_needed_attention, says_nothing_of_a_report_it_did_not_keep);
        }
    };
    ($make:expr) => {
        mod hygiene_store_contract {
            #[allow(unused_imports)]
            use super::*;
            $crate::__contract_cases!(hygiene_store; sync $make;
                keeps_a_servers_report_and_reads_it_back,
                keeps_a_servers_last_report_in_place_of_what_it_said_before,
                never_puts_an_older_report_back, reads_only_the_reports_said_since,
                keeps_each_server_apart, keeps_teams_apart, takes_text_whatever_a_program_put_in_it,
                another_teams_server_report_does_not_take_over_the_row,
                says_since_when_a_server_has_needed_attention, says_nothing_of_a_report_it_did_not_keep);
        }
    };
}
