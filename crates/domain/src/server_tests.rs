use super::*;

/// An active server whose agent last called at 10 s, its bucket answering.
fn called_at_ten_seconds() -> ServerRecord {
    let report = AgentReport::new("0.1.0", None);
    let mut record = ServerRecord::new(
        ServerId::parse("srv_1").unwrap(),
        crate::ids::TeamId::first(),
        &report,
        Timestamp::from_millis(0),
    );
    record.last_seen = Timestamp::from_millis(10_000);
    record
}

#[test]
fn goes_offline_when_its_agent_stops_calling() {
    let record = called_at_ten_seconds();
    assert_eq!(record.connection(Timestamp::from_millis(69_999)), Connection::Online);
    assert_eq!(record.connection(Timestamp::from_millis(70_000)), Connection::Offline);
}

#[test]
fn tells_its_team_once_it_goes_offline_and_once_it_is_back() {
    let at = Timestamp::from_millis;
    let record = called_at_ten_seconds();
    assert_eq!(record.to_tell(at(69_999)), None, "still online");
    assert_eq!(record.to_tell(at(70_000)), Some(Tell::WentOffline));
    let told = ServerRecord { offline_since: Some(at(10_000)), ..record.clone() };
    assert_eq!(told.to_tell(at(70_000)), None, "told already");
    let back = ServerRecord { last_seen: at(700_000), ..told };
    assert_eq!(back.to_tell(at(700_001)), Some(Tell::CameBack));
    let retired = ServerRecord { standing: Standing::Retired, ..record.clone() };
    assert_eq!(retired.to_tell(at(70_000)), None, "a retired server's going quiet is no news");
    let draining = ServerRecord { standing: Standing::Draining, ..record };
    assert_eq!(draining.to_tell(at(70_000)), Some(Tell::WentOffline), "its apps are still there");
}

/// A server its failover told offline before its minute was up is not back until its agent calls again: its
/// minute alone says nothing (decision 0177, `specs/tla/ServerOffline.tla`, `must-fail-minute`).
#[test]
fn is_not_back_until_its_agent_calls_again() {
    let at = Timestamp::from_millis;
    let told = ServerRecord { offline_since: Some(at(10_000)), ..called_at_ten_seconds() };
    assert_eq!(told.to_tell(at(45_000)), None, "told offline by its failover, it has not called since");
    let called = ServerRecord { last_seen: at(50_000), ..told };
    assert_eq!(called.to_tell(at(50_001)), Some(Tell::CameBack));
}

/// A router that cannot move to its agent's release serves on by the one it runs: only that is worth a word.
#[test]
fn says_what_its_router_runs_where_it_is_not_its_agents_release() {
    let runs = |version: Option<&str>| {
        let router_version = version.map(str::to_owned);
        ServerRecord { router_version, ..called_at_ten_seconds() }
    };
    assert_eq!(runs(Some("0.0.9")).router_apart(), Some("0.0.9"));
    assert_eq!(runs(Some("0.1.0")).router_apart(), None);
    assert_eq!(runs(None).router_apart(), None, "nobody said");
}

#[test]
fn says_what_going_offline_means_for_its_apps_and_how_long_it_was_gone() {
    let id = ServerId::parse("srv_1").unwrap();
    let at = Timestamp::from_millis;
    assert_eq!(
        went_offline(&id, at(0), at(185_000), OfflineApps::Serving),
        (
            "srv_1 went offline: its apps keep serving as they were, and deploys to it wait until it is back"
                .to_owned(),
            "its agent has not called for 3 minutes".to_owned()
        )
    );
    let refused = Unanswered::Failed("connection refused".to_owned());
    assert_eq!(
        went_offline(&id, at(0), at(60_000), OfflineApps::Waiting(refused)),
        (
            "srv_1 went offline and its router was not reached: its apps stay on it until it is back, or until \
             another of the team's servers takes them"
                .to_owned(),
            "its agent has not called for 1 minute; connection refused".to_owned()
        )
    );
    assert_eq!(
        went_offline(&id, at(0), at(60_000), OfflineApps::StartedElsewhere(Unanswered::NoAddress)),
        (
            "srv_1 went offline and its router was not reached: any apps it ran were started again on the \
             team's other servers"
                .to_owned(),
            "its agent has not called for 1 minute; it never said where its router is reached".to_owned()
        )
    );
    assert_eq!(
        came_back(&id, at(0), at(720_000)),
        ("srv_1 is back online after 12 minutes".to_owned(), "its agent is calling again".to_owned())
    );
}

/// A failover tells its team the server went offline as soon as half a minute (decision 0177): under a minute is
/// said in seconds, never rounded up to a minute it was not.
#[test]
fn says_in_seconds_how_long_it_was_gone_under_a_minute() {
    let id = ServerId::parse("srv_1").unwrap();
    let at = Timestamp::from_millis;
    let (_, why) =
        went_offline(&id, at(10_000), at(47_000), OfflineApps::StartedElsewhere(Unanswered::NoAddress));
    assert_eq!(why, "its agent has not called for 37 s; it never said where its router is reached");
    let (what, _) = came_back(&id, at(10_000), at(57_400));
    assert_eq!(what, "srv_1 is back online after 47 s");
}
