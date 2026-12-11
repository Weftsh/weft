use super::*;

const DAY: u64 = 24 * 3600 * 1000;

fn link(expires_at: u64) -> ShareLinkRecord {
    ShareLinkRecord {
        id: "shl_1".to_owned(),
        branch: "feature/login".to_owned(),
        made_by: "octocat".to_owned(),
        made_at: Timestamp::from_millis(0),
        expires_at: Timestamp::from_millis(expires_at),
        revoked: None,
    }
}

#[test]
fn is_listed_until_it_runs_out_revoked_or_not() {
    let mut record = link(3 * DAY);
    assert!(record.listed_at(Timestamp::from_millis(3 * DAY - 1)));
    assert!(!record.listed_at(Timestamp::from_millis(3 * DAY)));
    record.revoke("octocat", Timestamp::from_millis(DAY));
    assert!(record.listed_at(Timestamp::from_millis(2 * DAY)));
}

#[test]
fn is_named_to_routers_as_revoked_until_a_day_after_it_runs_out_and_only_once_revoked() {
    let mut record = link(3 * DAY);
    assert!(
        !record.refused_at(Timestamp::from_millis(DAY)),
        "not revoked: routers judge it by its end alone"
    );
    record.revoke("octocat", Timestamp::from_millis(DAY));
    assert!(record.refused_at(Timestamp::from_millis(DAY)));
    assert!(
        record.refused_at(Timestamp::from_millis(3 * DAY)),
        "run out by this clock, maybe not by a router's"
    );
    assert!(record.refused_at(Timestamp::from_millis(4 * DAY - 1)));
    assert!(!record.refused_at(Timestamp::from_millis(4 * DAY)));
}

#[test]
fn keeps_the_first_revocation() {
    let mut record = link(3 * DAY);
    assert!(record.revoke("octocat", Timestamp::from_millis(DAY)));
    assert!(!record.revoke("hubot", Timestamp::from_millis(2 * DAY)));
    assert_eq!(
        record.revoked,
        Some(Revocation { by: "octocat".to_owned(), at: Timestamp::from_millis(DAY) })
    );
}
