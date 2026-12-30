//! Rows this release cannot read, as a later one or an earlier fault leaves them: each costs itself, what must stay
//! shut stays shut, and everything read beside it is read.

use std::time::Duration;

use weft_domain::abuse::TakenDownBy;
use weft_domain::{
    JobId, ProjectId, ProjectSlug, RevisionStatus, ServerId, TeamId, Timestamp, WebhookChange,
    WebhookEndpointId, WebhookEventType,
};
use weft_ports::{
    AbuseStore, BypassStore, CloudStore, DeploymentStore, HygieneStore, JobQueue, ProjectStore,
    ReferralStore, ServerStore, WebhookMessage, WebhookStore,
};
use weft_testkit::project_store::project;
use weft_testkit::referral_store::signed_up;
use weft_testkit::traced_through;

use crate::PgStores;
use crate::tests::{fresh, run};

async fn sql(stores: &PgStores, statement: &'static str) {
    let done = sqlx::query(statement).execute(&stores.pool).await.unwrap();
    assert!(done.rows_affected() > 0, "{statement} changed nothing");
}

/// What a later release's migration does before it writes a word this one has not: `check` holds its column to those
/// known here, and an operator who goes back a release keeps the wider database.
async fn widened(stores: &PgStores, check: &'static str) {
    sqlx::query(check).execute(&stores.pool).await.unwrap();
}

fn id(text: &str) -> ProjectId {
    ProjectId::parse(text).unwrap()
}

/// Settings as a later release may keep them, or an earlier one has.
#[test]
fn a_project_with_a_setting_nobody_can_read_stops_no_other_and_can_be_set_right() {
    run(async {
        let (stores, ()) = fresh().await;
        for (id, name) in [("prj_a", "blog"), ("prj_b", "shop"), ("prj_c", "wiki")] {
            ProjectStore::create(&stores, project(id, "team_1", name)).await.unwrap();
        }
        let whole = stores.by_id(&id("prj_a")).await.unwrap().unwrap();
        sql(
            &stores,
            "UPDATE projects SET root_directory = '.. ', build_settings = '{\"build_command\": [1]}', \
             firewall_rules = 'block=203.0.113.7 challenge=198.51.100.0/24', \
             access_grantees = 'user:ann group:finance', downtime_alert_delay_seconds = -5, \
             deploy_paths = '{docs,src/a?.ts}' WHERE id = 'prj_b'",
        )
        .await;

        let team = TeamId::parse("team_1").unwrap();
        for read in
            [ProjectStore::all(&stores).await.unwrap(), ProjectStore::list(&stores, &team).await.unwrap()]
        {
            let names: Vec<&str> = read.iter().map(|p| p.name.as_str()).collect();
            assert_eq!(names, ["blog", "shop", "wiki"]);
            assert_eq!(read.first(), Some(&whole), "the others read as they are");
        }
        let shop = stores.find(&team, &ProjectSlug::parse("shop").unwrap()).await.unwrap().unwrap();
        assert_eq!(
            shop.root.as_ref().unwrap().as_str(),
            "(cannot be read: ..)",
            "no build runs on the whole repository"
        );
        assert!(
            shop.build.custom_dockerfile().is_some(),
            "and none is made some other way: {:?}",
            shop.build
        );
        for visitor in ["203.0.113.7", "198.51.100.4", "2001:db8::1"] {
            assert!(!shop.firewall.admits(visitor.parse().unwrap()), "{visitor}");
        }
        let named: Vec<String> = shop.access.grantees().iter().map(ToString::to_string).collect();
        assert_eq!(named, ["user:ann", "group:finance"], "a person sees who is named");
        assert!(!shop.access.team_members, "and nobody else is let in");

        assert!(shop.deploy_paths.counts(&["web/a.ts"]), "a push of what the list may name deploys");

        assert!(stores.set_root(&shop.id, None).await.unwrap());
        let mut anew = |settings: &mut weft_ports::Settings| {
            settings.build = whole.build.clone();
            true
        };
        assert!(stores.change_settings(&shop.id, &mut anew).await.unwrap().is_some());
        let right = stores.by_id(&shop.id).await.unwrap().unwrap();
        assert_eq!((right.root, right.build), (None, whole.build));
    });
}

#[test]
fn a_project_whose_repository_nobody_can_read_is_left_out_and_the_others_are_read() {
    run(async {
        let (stores, ()) = fresh().await;
        for (id, name) in [("prj_a", "blog"), ("prj_b", "shop")] {
            ProjectStore::create(&stores, project(id, "team_1", name)).await.unwrap();
        }
        sql(&stores, "UPDATE projects SET repo = 'not a repository' WHERE id = 'prj_b'").await;
        let read: Vec<ProjectId> =
            ProjectStore::all(&stores).await.unwrap().into_iter().map(|p| p.id).collect();
        assert_eq!(read, [id("prj_a")]);
        assert!(stores.by_id(&id("prj_b")).await.is_err(), "asked for alone, it says why");
    });
}

#[test]
fn a_job_nobody_can_read_holds_up_no_other() {
    run(async {
        let (stores, ()) = fresh().await;
        for n in 1..=3 {
            let job = weft_testkit::job_queue::build_job(&format!("job_{n}"), &format!("rev_{n}"), n);
            JobQueue::enqueue(&stores, job).await.unwrap();
        }
        widened(&stores, "ALTER TABLE jobs DROP CONSTRAINT jobs_kind_check").await;
        sql(&stores, "UPDATE jobs SET kind = 'export' WHERE id = 'job_1'").await;
        sql(&stores, "UPDATE jobs SET root_directory = '.. ' WHERE id = 'job_2'").await;
        let (now, lease) = (Timestamp::from_millis(10), Duration::from_secs(1));
        let (server, projects) = (ServerId::parse("srv_a").unwrap(), [id("prj_1")]);
        let mut claimed = Vec::new();
        while let Some(job) =
            JobQueue::claim(&stores, &server, &projects, now, lease, &|_| true).await.unwrap()
        {
            claimed.push(job);
        }
        let ids: Vec<&str> = claimed.iter().map(|job| job.id.as_str()).collect();
        assert_eq!(ids, ["job_2", "job_3"]);
        let weft_domain::JobKind::Build { root: Some(root), .. } = &claimed[0].kind else {
            panic!("{claimed:?}")
        };
        assert_eq!(
            root.as_str(),
            "(cannot be read: ..)",
            "its build fails with these words, and it is settled"
        );

        // The last try of each, one of them now of a kind nobody can read.
        sql(&stores, "UPDATE jobs SET attempts = max_attempts").await;
        sql(&stores, "UPDATE jobs SET kind = 'export' WHERE id = 'job_2'").await;
        let expired = JobQueue::expire(&stores, now.plus(lease).plus(lease)).await.unwrap();
        assert_eq!(
            expired.iter().map(|job| job.id.clone()).collect::<Vec<_>>(),
            [JobId::parse("job_3").unwrap()]
        );
    });
}

/// The other's row is written by hand, as a later release's word for who took a project down would be.
#[test]
fn a_takedown_by_somebody_nobody_can_read_still_holds() {
    run(async {
        let (stores, ()) = fresh().await;
        sql(
            &stores,
            "INSERT INTO takedowns (project, down, cleared, taken_by, reason, taken_at) VALUES \
             ('prj_a', true, false, 'check', 'Listed', 1), ('prj_b', true, false, 'court', 'An order', 2)",
        )
        .await;
        let down: Vec<_> =
            stores.taken_down().await.unwrap().into_iter().map(|t| (t.project, t.by)).collect();
        assert_eq!(down, [(id("prj_b"), TakenDownBy::Operator), (id("prj_a"), TakenDownBy::Check)]);
        assert!(stores.takedown_of(&id("prj_b")).await.unwrap().is_some());
    });
}

#[test]
fn a_revision_keeps_its_route_when_what_it_says_of_itself_does_not_read() {
    run(async {
        let (stores, ()) = fresh().await;
        for (n, project) in [(1, "prj_a"), (2, "prj_b"), (3, "prj_c")] {
            let made = weft_testkit::deployment_store::revision(
                &format!("rev_{n}"),
                project,
                RevisionStatus::Ready,
                n,
            );
            stores.add_revision(made).await.unwrap();
        }
        sql(&stores, "UPDATE revisions SET running = '{\"site\": 7}', smoke = '[]' WHERE id = 'rev_1'").await;
        widened(&stores, "ALTER TABLE revisions DROP CONSTRAINT revisions_environment_check").await;
        sql(&stores, "UPDATE revisions SET environment = 'staging' WHERE id = 'rev_2'").await;
        let projects = [id("prj_a"), id("prj_b"), id("prj_c")];
        let ready: Vec<usize> =
            stores.routed(&projects).await.unwrap().iter().map(|r| r.ready.len()).collect();
        assert_eq!(ready, [1, 0, 1], "an environment nobody can read is served as none");
        assert_eq!(
            stores.revisions(&projects[0]).await.unwrap().first().map(|r| r.running.clone()),
            Some(None)
        );
        let newest: Vec<bool> =
            stores.standing(&projects).await.unwrap().iter().map(|s| s.newest.is_some()).collect();
        assert_eq!(newest, [true, false, true]);
    });
}

#[test]
fn a_word_nobody_can_read_costs_its_own_token_or_server_and_no_other() {
    run(async {
        let (stores, ()) = fresh().await;
        widened(&stores, "ALTER TABLE bypass_tokens DROP CONSTRAINT bypass_tokens_scope_check").await;
        sql(
            &stores,
            "INSERT INTO bypass_tokens (id, project, digest, scope, created_at) VALUES \
             ('byp_1', 'prj_a', 'one', 'one-branch', 1), ('byp_2', 'prj_a', 'two', 'previews', 2)",
        )
        .await;
        let tokens: Vec<String> =
            stores.of_projects(&[id("prj_a")]).await.unwrap().into_iter().map(|(_, t)| t.id).collect();
        assert_eq!(tokens, ["byp_2"], "a scope nobody can read opens nothing");

        let team = TeamId::parse("team_1").unwrap();
        sql(
            &stores,
            "INSERT INTO server_hygiene (server, team, at, body) VALUES \
             ('srv_a', 'team_1', 1, '{\"reboot_required\": false, \"version_drift\": false, \"unattended_upgrades\": \"paused\"}'), \
             ('srv_b', 'team_1', 1, '{\"reboot_required\": false, \"version_drift\": false, \"unattended_upgrades\": \"active\"}')",
        )
        .await;
        let read = HygieneStore::read(&stores, &team, Timestamp::from_millis(0)).await.unwrap();
        assert_eq!(read.iter().map(|r| r.server.as_str()).collect::<Vec<_>>(), ["srv_b"]);

        for server in ["srv_a", "srv_b"] {
            let report = weft_domain::AgentReport::new("0.1.0", None);
            stores
                .seen(&ServerId::parse(server).unwrap(), &team, &report, Timestamp::from_millis(5))
                .await
                .unwrap();
        }
        sql(&stores, "UPDATE servers SET standing = 'asleep' WHERE id = 'srv_a'").await;
        let servers = ServerStore::list(&stores, &team).await.unwrap();
        assert_eq!(servers.iter().map(|s| s.id.as_str()).collect::<Vec<_>>(), ["srv_b"]);
    });
}

#[test]
fn a_cloud_account_nobody_can_read_costs_itself_alone_and_its_token_is_never_said() {
    run(async {
        let (stores, ()) = fresh().await;
        sql(
            &stores,
            "INSERT INTO team_cloud_accounts (team, provider, region, max_servers, sealed_token, created_at, scaling) \
             VALUES ('team_1', 'hetzner', 'fsn1', 3, 'sealed-one', 1, 'by-the-moon'), \
             ('team_1', 'vultr', 'ams', 3, 'sealed-two', 1, 'on'), \
             ('team_2', 'hetzner', 'nbg1', 3, 'sealed-three', 1, 'on')",
        )
        .await;
        let teams = ["team_1", "team_2"].map(|team| TeamId::parse(team).unwrap());
        let (read, said) = traced_through(stores.accounts_of(&teams)).await;
        let read = read.unwrap();
        let regions: Vec<_> = read.iter().map(|a| (a.team.as_str(), a.region.as_str())).collect();
        assert_eq!(regions, [("team_1", "ams"), ("team_2", "nbg1")]);

        let left_out: Vec<_> = said.iter().filter(|line| line.fields.contains_key("left_out")).collect();
        let [line] = left_out[..] else { panic!("one line: {said:?}") };
        let error = "a row in `team_cloud_accounts` does not read back: scaling by-the-moon";
        assert!(line.fields["error"].ends_with(error), "{line:?}");
        assert_eq!(line.fields["rows"], "team_1");
        let said = format!("{said:?}");
        let (text, bytes) = ("sealed-one", format!("{:?}", b"sealed-one"));
        let hex: String = text.bytes().map(|byte| format!("{byte:02x}")).collect();
        for token in [text, bytes.trim_matches(['[', ']']), &hex] {
            assert!(!said.contains(token), "{said}");
        }
    });
}

/// Holds what `said` has of rows left out to one line, of the row `name` alone.
fn one_left_out(said: &[weft_testkit::TracedEvent], name: &str, error: &str) {
    let left_out: Vec<_> = said.iter().filter(|line| line.fields.contains_key("left_out")).collect();
    let [line] = left_out[..] else { panic!("one line: {said:?}") };
    assert!(line.fields["error"].ends_with(error), "{line:?}");
    assert_eq!((line.fields["rows"].as_str(), line.fields["left_out"].as_str()), (name, "1"));
}

#[test]
fn a_server_nobody_can_read_costs_no_other_of_the_teams_asked_for() {
    run(async {
        let (stores, ()) = fresh().await;
        sql(
            &stores,
            "INSERT INTO servers (id, team, agent_version, first_seen, last_seen, standing) VALUES \
             ('srv_many_1', 'team_1', '0.1.0', 1, 1, 'dozing'), ('srv_many_2', 'team_1', '0.1.0', 1, 1, 'active'), \
             ('srv_many_3', 'team_2', '0.1.0', 1, 1, 'active')",
        )
        .await;
        let teams = ["team_1", "team_2"].map(|team| TeamId::parse(team).unwrap());
        let (read, said) = traced_through(stores.list_of(&teams)).await;
        let read = read.unwrap();
        assert_eq!(read.iter().map(|s| s.id.as_str()).collect::<Vec<_>>(), ["srv_many_2", "srv_many_3"]);
        one_left_out(&said, "srv_many_1", "a row in `servers` does not read back: standing dozing");
    });
}

#[test]
fn a_server_made_in_a_cloud_nobody_can_read_costs_no_other_of_the_teams_asked_for() {
    run(async {
        let (stores, ()) = fresh().await;
        sql(
            &stores,
            "INSERT INTO cloud_servers (id, team, provider, machine, region, created_at) VALUES \
             ('srv_made_1', 'team_1', 'the-moon', '1', 'fsn1', 1), ('srv_made_2', 'team_1', 'hetzner', '2', 'fsn1', 1), \
             ('srv_made_3', 'team_2', 'hetzner', '3', 'fsn1', 1)",
        )
        .await;
        let teams = ["team_1", "team_2"].map(|team| TeamId::parse(team).unwrap());
        let (read, said) = traced_through(stores.servers_of(&teams)).await;
        let read = read.unwrap();
        assert_eq!(read.iter().map(|s| s.id.as_str()).collect::<Vec<_>>(), ["srv_made_2", "srv_made_3"]);
        let error = "`the-moon` is not a cloud Weft creates servers in: digitalocean, hetzner or vultr";
        one_left_out(&said, "srv_made_1", error);
    });
}

/// An endpoint asking for an event of a later release, and a delivery of one.
#[test]
fn an_event_nobody_can_read_costs_itself_and_no_other_event_endpoint_or_team() {
    run(async {
        let (stores, ()) = fresh().await;
        sql(
            &stores,
            "INSERT INTO webhook_endpoints (id, team, url, events, sealed_secret, created_at, updated_at) VALUES \
             ('whook_1', 'team_1', 'https://hooks.example.com/a', '{deploy.failed,server.moved}', '', 1, 1), \
             ('whook_2', 'team_1', 'not a url', '{deploy.failed}', '', 1, 1), \
             ('whook_3', 'team_2', 'https://hooks.example.com/c', '{deploy.failed}', '', 1, 1)",
        )
        .await;
        let team = TeamId::parse("team_1").unwrap();
        let listening = stores.listening(&team, WebhookEventType::DeployFailed).await.unwrap();
        assert_eq!(listening.iter().map(|e| e.id.as_str()).collect::<Vec<_>>(), ["whook_1"]);
        assert_eq!(listening, WebhookStore::list(&stores, &team).await.unwrap());

        assert_eq!(listening[0].events, [WebhookEventType::DeployFailed]);
        let change = WebhookChange {
            url: None,
            events: Some(vec![WebhookEventType::DeploySucceeded]),
            enabled: Some(false),
        };
        let at = Timestamp::from_millis(2);
        let paused =
            WebhookStore::change(&stores, &team, &listening[0].id, &change, at).await.unwrap().unwrap();
        assert!(!paused.enabled);
        let (kept,): (Vec<String>,) =
            sqlx::query_as("SELECT events FROM webhook_endpoints WHERE id = 'whook_1'")
                .fetch_one(&stores.pool)
                .await
                .unwrap();
        assert_eq!(kept, ["deploy.succeeded", "server.moved"], "what nobody here can read is not taken away");

        let now = Timestamp::from_millis(5);
        for (team, endpoint) in [("team_1", "whook_1"), ("team_2", "whook_3")] {
            let (team, endpoint) =
                (TeamId::parse(team).unwrap(), WebhookEndpointId::parse(endpoint).unwrap());
            let event = WebhookEventType::DeployFailed;
            let message = WebhookMessage { event, msg_id: "msg_1", payload: "{}", due: now };
            WebhookStore::enqueue(&stores, &team, &endpoint, &message, 10).await.unwrap();
        }
        sql(&stores, "UPDATE webhook_deliveries SET event = 'server.moved' WHERE team = 'team_1'").await;
        let claimed = WebhookStore::claim(&stores, now, Duration::from_secs(60), 10).await.unwrap();
        assert_eq!(claimed.iter().map(|d| d.team.as_str()).collect::<Vec<_>>(), ["team_2"]);
    });
}

#[test]
fn referrals_nobody_can_read_hold_up_no_other_that_waits() {
    run(async {
        let (stores, ()) = fresh().await;
        for n in 1..=5 {
            signed_up(&stores, &format!("rfr_{n}"), &format!("hubot-{n}"), n).await;
        }
        sql(
            &stores,
            "UPDATE referrals SET referred_login = 'not a login' WHERE id IN ('rfr_2', 'rfr_3', 'rfr_4')",
        )
        .await;
        let mut taken = Vec::new();
        for millis in [10, 11, 12, 13] {
            let two =
                stores.take_waiting(Timestamp::from_millis(millis), Duration::from_secs(1), 2).await.unwrap();
            taken.push(two.into_iter().map(|r| r.id).collect::<Vec<_>>());
        }
        assert_eq!(taken, [vec!["rfr_1"], vec![], vec!["rfr_5"], vec![]]);
    });
}

#[path = "tests_unreadable_plans.rs"]
mod plans;
#[path = "tests_unreadable_stops.rs"]
mod stops;
