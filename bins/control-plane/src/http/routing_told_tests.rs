//! What a server is told to hold an app to once a deploy has the say over its memory: `Told` in
//! `specs/tla/AppMemory.tla` (decision 0257). A deploy gets the say as it is claimed, by the store's own step.

use std::pin::pin;
use std::task::{Context, Poll, Waker};

use axum::http::{Method, StatusCode};
use serde_json::json;
use weft_domain::{
    AgentReport, MemoryFigure, MemoryFigures, MoveCause, MoveEvent, RevisionId, SpreadEvent, TeamId,
    Timestamp, Wants,
};
use weft_ports::{Clock, FigureStore, MoveStore, ServerStore, SpreadStore};

use super::super::routing_table::table_for;
use super::tests::{Figures, Shop, all, booked, id, production};
use super::*;
use crate::http::tests::{agent, authed};
use EnvTarget::{Preview, Production};

const PREVIEW: (&str, Option<u64>) = ("idea--shop", Some(256));

/// What srv_a is told where production has `figure` and the previews what they had.
fn with_preview(figure: u64) -> Figures {
    all(&[production(Some(figure)), vec![PREVIEW]].concat())
}

impl Shop {
    /// shop on srv_a, 512 set aside for production and 256 for the previews, a build of each live, and nothing less set
    /// aside from now on, as while the step after a deploy (`Settle`) is still owed. With the two builds.
    async fn still_owed() -> (Self, [String; 2]) {
        let (shop, built) = Self::on(("srv_a", 512), ("srv_a", 256)).await;
        shop.state.servers.fail_settling(true);
        (shop, built)
    }

    /// shop on srv_a with 512, whose production srv_b and srv_c serve too.
    async fn served_by_three() -> Self {
        let (shop, _) = Self::on(("srv_a", 512), ("srv_a", 256)).await;
        for server in ["srv_b", "srv_c"] {
            shop.spreads(server).await;
            let (project, on) = (&shop.project, id(server));
            assert!(shop.state.servers.advance_spread(project, &on, SpreadEvent::Serve).await.unwrap());
        }
        shop
    }

    /// The team's log has one entry of Weft's own: that a deploy of 1024 ended srv_b's spread, and why.
    async fn says_once_that_srv_b_ended(&self) {
        let (_, log) = authed(&self.app, Method::GET, "/v1/activity", None).await;
        let said: Vec<_> = log.as_array().unwrap().iter().filter(|entry| entry["by"] == "weft").collect();
        let [entry] = said.as_slice() else { panic!("one entry, of srv_b's: {log}") };
        assert_eq!(entry["what"], "shop's production leaves srv_b");
        let why = "a deploy sets 1024 MB aside for it, and srv_b's agent is from before memory settings and would give it less";
        assert_eq!(entry["why"], why);
    }

    async fn aside(&self, environment: EnvTarget) -> u64 {
        let placed = self.state.servers.placements_of(std::slice::from_ref(&self.project)).await.unwrap();
        placed.iter().find(|p| p.environment == environment).unwrap().memory_mb
    }

    /// What srv_a asks for as it is handed `deploy`, made at `made_at`, while the project says `memory_mb` for all.
    fn wants(&self, environment: EnvTarget, deploy: &str, made_at: Timestamp, memory_mb: u64) -> Wants {
        let figure = MemoryFigure::parse(&memory_mb.to_string()).unwrap();
        Wants {
            project: self.project.clone(),
            environment,
            server: id("srv_a"),
            deploy: RevisionId::parse(deploy).unwrap(),
            made_at,
            figures: MemoryFigures { production: figure, previews: figure },
        }
    }
}

#[tokio::test]
async fn a_deploy_with_less_is_built_with_its_figure_and_routed_with_it_once_live() {
    let (shop, _) = Shop::still_owed().await;
    shop.says(Production, 128).await;
    shop.deploys("main").await;
    let job = shop.claims("srv_a", None).await;
    assert_eq!(job["work"]["memory_mb"], 128, "its process starts with it: {job}");
    assert_eq!(shop.told("srv_a").await, with_preview(512), "the version before is live still");

    shop.ends("srv_a", &job).await;
    assert_eq!(shop.told("srv_a").await, with_preview(128), "on its own name and on its domain");
    assert_eq!(shop.aside(Production).await, 512, "while more is set aside");
}

/// `AppMemoryMC.must-fail-raised.cfg`: told what is set aside, the agent would raise the new process to it.
#[tokio::test]
async fn a_deploy_that_goes_live_while_a_move_holds_room_is_not_raised_to_what_is_set_aside() {
    let (shop, _) = Shop::on(("srv_a", 512), ("srv_a", 256)).await;
    shop.says(Production, 128).await;
    let deploy = shop.deploys("main").await;
    let job = shop.claims("srv_a", None).await;
    shop.books(512).await;
    shop.ends("srv_a", &job).await;
    assert_eq!(shop.aside(Production).await, 512, "the move holds the old figure");
    assert_eq!(shop.told("srv_a").await, with_preview(128));
    assert_eq!(shop.told("srv_b").await, all(&production(Some(512))), "what the move booked there");
    assert_eq!(shop.builds_again("srv_b", &deploy).await, Some(512), "and its build there says so too");
}

#[tokio::test]
async fn a_production_rolled_back_has_what_is_set_aside() {
    let (shop, [before, _]) = Shop::still_owed().await;
    shop.says(Production, 128).await;
    let after = shop.built("srv_a", "main").await;
    assert_eq!(shop.told("srv_a").await, with_preview(128));
    let (_, live) = authed(&shop.app, Method::POST, "/v1/projects/shop/rollback", None).await;
    assert_eq!(live["id"].as_str(), Some(&*before), "{live}");
    assert_eq!(shop.told("srv_a").await, with_preview(512));
    for build in [before, after] {
        assert_eq!(shop.builds_again("srv_a", &build).await, Some(512), "as its routes say");
    }
}

#[tokio::test]
async fn an_older_deploy_handed_out_after_a_newer_one_is_built_with_what_is_set_aside() {
    let (shop, _) = Shop::still_owed().await;
    shop.says(Production, 128).await;
    shop.deploys("main").await;
    let later = Timestamp::from_millis(shop.state.clock.now().as_millis() + 60_000);
    let newer = shop.wants(Production, "rev_newer", later, 128);
    let handed = shop.state.servers.hand_memory(&newer, &|_| None).await.unwrap();
    assert_eq!(handed.map(|handed| handed.memory_mb), Ok(128));
    let job = shop.claims("srv_a", None).await;
    assert_eq!(job["work"]["memory_mb"], 512, "{job}");
}

#[tokio::test]
async fn a_build_of_the_live_deploy_made_again_says_what_its_routes_say() {
    let (shop, _) = Shop::still_owed().await;
    shop.says(Production, 128).await;
    let live = shop.built("srv_a", "main").await;
    assert_eq!(shop.told("srv_a").await["shop"], Some(128));
    assert_eq!(shop.builds_again("srv_a", &live).await, Some(128));
}

/// Nothing of shop is routed, so no switch would come before a build: the server with the room for it builds it at once.
#[tokio::test]
async fn an_app_whose_first_deploy_failed_is_built_with_more_on_the_server_it_moves_to_for_that() {
    let shop = Shop::new().await;
    shop.sets_aside(Production, ("srv_a", 512)).await;
    shop.deploys("main").await;
    let first = shop.claims("srv_a", None).await;
    let report = format!("/v1/agent/jobs/{}/report", first["id"].as_str().unwrap());
    let failed = json!({"server": "srv_a", "succeeded": false, "detail": "npm run build exited with 1"});
    assert_eq!(agent(&shop.app, &report, failed).await.0, StatusCode::OK);

    shop.says(Production, 8193).await;
    let calls = AgentReport { takes_memory: true, ..AgentReport::new("0.1.0", Some(16_384)) };
    let now = shop.state.clock.now();
    assert!(shop.state.servers.seen(&id("srv_c"), &TeamId::first(), &calls, now).await.unwrap());
    let cause = MoveCause::Memory;
    let moving = Move { to: id("srv_c"), cause, booked_at: now, ..booked(&shop.project, 8193) };
    let its = moving.id.clone();
    assert!(shop.state.servers.book(moving).await.unwrap());

    let again = shop.deploys("main").await;
    assert_eq!(shop.claims("srv_a", None).await, json!(null), "it has 8192 MB in all");
    let job = shop.claims("srv_c", None).await;
    assert_eq!(
        (job["work"]["revision"].as_str(), job["work"]["memory_mb"].as_u64()),
        (Some(&*again), Some(8193))
    );
    assert_eq!(shop.aside(Production).await, 512, "on srv_a, which has no more");
    shop.ends("srv_c", &job).await;
    for event in [MoveEvent::Stage, MoveEvent::Switch] {
        assert_eq!(shop.told("srv_c").await, all(&production(Some(8193))), "before {event:?}");
        shop.takes(&its, event).await;
    }
    assert_eq!(shop.told("srv_c").await, all(&production(Some(8193))), "it runs there");
    assert_eq!(shop.aside(Production).await, 8193);
}

/// The previews share one figure, whichever of them was handed it.
#[tokio::test]
async fn a_preview_with_less_that_is_ready_changes_the_figure_of_the_previews_alone() {
    let (shop, [_, idea]) = Shop::still_owed().await;
    shop.says(Preview, 128).await;
    shop.deploys("other").await;
    let job = shop.claims("srv_a", None).await;
    assert_eq!(job["work"]["memory_mb"], 128, "{job}");
    assert_eq!(shop.told("srv_a").await, with_preview(512), "it is not ready yet");
    shop.ends("srv_a", &job).await;
    let previews = vec![("idea--shop", Some(128)), ("other--shop", Some(128))];
    assert_eq!(shop.told("srv_a").await, all(&[production(Some(512)), previews].concat()));
    assert_eq!(shop.aside(Preview).await, 256);
    assert_eq!(shop.builds_again("srv_a", &idea).await, Some(128), "as its route says");
}

/// `SpreadMemoryMC.must-fail-told.cfg`: told what is set aside, the spread's agent would start the version with more than
/// it is to have, and might never lower it. It is told no less while the version before is live.
#[tokio::test]
async fn a_server_that_production_is_spread_to_is_told_the_live_deploys_own_figure() {
    let (shop, [before, _]) = Shop::still_owed().await;
    shop.spreads("srv_c").await;
    shop.says(Production, 128).await;
    shop.deploys("main").await;
    let job = shop.claims("srv_a", None).await;
    assert_eq!(shop.told("srv_c").await, all(&production(Some(512))), "the version before is live still");
    assert_eq!(shop.builds_again("srv_c", &before).await, Some(512));
    shop.ends("srv_a", &job).await;
    assert_eq!(shop.told("srv_a").await, with_preview(128));
    assert_eq!(shop.told("srv_c").await, all(&production(Some(128))));
    let live = job["work"]["revision"].as_str().unwrap();
    assert_eq!(shop.builds_again("srv_c", live).await, Some(128), "as its route says");
}

/// `SpreadMemoryMC.must-fail-hears.cfg`: the 512 came with the home's new server, and no deploy asked for it.
#[tokio::test]
async fn a_spread_with_more_than_its_home_got_in_a_failover_is_told_what_it_has() {
    let (shop, _) = Shop::on(("srv_a", 512), ("srv_a", 256)).await;
    shop.spreads("srv_c").await;
    shop.says(Production, 2048).await;
    let live = shop.built("srv_a", "main").await;
    assert_eq!(shop.told("srv_c").await, all(&production(Some(2048))));
    let of = std::slice::from_ref(&shop.project);
    let placed = shop.state.servers.placements_of(of).await.unwrap();
    let home = placed.iter().find(|p| p.environment == Production).unwrap();
    let now = shop.state.clock.now();
    // As if srv_a had been quiet since before now, and srv_b had not.
    let later = Timestamp::from_millis(now.as_millis() + 1);
    let calls = AgentReport::new("0.1.0", Some(8192));
    assert!(shop.state.servers.seen(&id("srv_b"), &TeamId::first(), &calls, later).await.unwrap());
    let moved = shop.state.servers.fail_over(home, &id("srv_b"), 512, now, later, "srv_a failed").await;
    assert!(moved.unwrap());
    assert_eq!(shop.told("srv_b").await["shop"], Some(512));
    assert_eq!(shop.told("srv_c").await, all(&production(Some(2048))));
    assert_eq!(shop.builds_again("srv_c", &live).await, Some(2048));
}

/// The spread's server hears at once that it is to raise the app there, or that its spread leaves, and the log says why.
#[tokio::test]
async fn a_deploy_that_changes_spreads_is_announced_and_each_that_ends_is_in_the_activity_log() {
    let shop = Shop::served_by_three().await;
    let hears = async |figure| {
        shop.says(Production, figure).await;
        shop.deploys("main").await;
        let mut changes = shop.state.changes.subscribe_all();
        changes.mark_unchanged();
        let job = shop.claims("srv_a", None).await;
        let heard = changes.has_changed().unwrap();
        shop.ends("srv_a", &job).await;
        heard
    };
    assert!(!hears(512).await, "the deploy changes nothing on them");
    assert!(hears(1024).await);
    assert_eq!(shop.told("srv_c").await, all(&production(Some(1024))));
    shop.says_once_that_srv_b_ended().await;
}

/// The hand-out ended srv_b's spread, and then the queue did not answer: no later claim ends it, so none would say so.
#[tokio::test]
async fn a_claim_that_fails_after_it_ended_a_spread_has_said_so_and_told_the_teams_servers() {
    let shop = Shop::served_by_three().await;
    shop.says(Production, 1024).await;
    shop.deploys("main").await;
    let mut changes = shop.state.changes.subscribe_all();
    changes.mark_unchanged();
    shop.state.jobs.fail_claims(true);
    let hello = json!({"server": "srv_a", "memory_mb": 8192, "takes_memory": true, "spreads": true});
    let (status, answer) = agent(&shop.app, "/v1/agent/claim", hello).await;
    assert_eq!(status, StatusCode::SERVICE_UNAVAILABLE, "{answer}");
    shop.says_once_that_srv_b_ended().await;
    assert!(changes.has_changed().unwrap(), "srv_c is to raise the app now, and srv_b to let it go");

    shop.state.jobs.fail_claims(false);
    assert_eq!(shop.claims("srv_a", None).await["work"]["memory_mb"], 1024, "the deploy still waited");
    shop.says_once_that_srv_b_ended().await;
}

/// A preview of 1024 has the say as it is read. Then one of another branch is handed 128, which is set aside, and only
/// then are the placements read.
#[tokio::test]
async fn a_deploy_between_the_two_reads_leads_to_no_more_than_is_set_aside() {
    for of_a_job in [false, true] {
        let (shop, _) = Shop::on(("srv_a", 512), ("srv_a", 256)).await;
        shop.says(Preview, 1024).await;
        let other = shop.built("srv_a", "other").await;
        assert_eq!(shop.told("srv_a").await["other--shop"], Some(1024));
        let less = shop.wants(Preview, "rev_newer", Timestamp::from_millis(u64::MAX), 128);
        shop.state.servers.after_the_next_read(move |servers| {
            // The fake answers at once.
            let mut now = Context::from_waker(Waker::noop());
            let handed = pin!(servers.hand_memory(&less, &|_| None)).poll(&mut now);
            assert!(matches!(handed, Poll::Ready(Ok(Ok(handed))) if handed.memory_mb == 128));
            let settled = pin!(servers.settle_memory(&less.project, Preview, &less.deploy)).poll(&mut now);
            assert!(matches!(settled, Poll::Ready(Ok(true))), "less is set aside");
        });
        let told = if of_a_job {
            shop.job_says("srv_a", &other, Preview).await
        } else {
            shop.told("srv_a").await["other--shop"]
        };
        assert_eq!(told, Some(128), "of a job: {of_a_job}");
        assert_eq!(shop.aside(Preview).await, 128);
    }
}

#[tokio::test]
async fn a_table_reads_who_has_the_say_once_however_many_projects_there_are() {
    let (shop, _) = Shop::on(("srv_a", 512), ("srv_a", 256)).await;
    for more in 0..5 {
        let new = json!({"name": format!("more-{more}"), "repo": "acme/more"});
        let (status, made) = authed(&shop.app, Method::POST, "/v1/projects", Some(new)).await;
        assert_eq!(status, StatusCode::CREATED, "{made}");
    }
    let before = shop.state.servers.says_reads();
    let table = table_for(&shop.state, &TeamId::first(), Some(&id("srv_a"))).await;
    assert!(!table.ok().unwrap().routes.is_empty());
    assert_eq!(shop.state.servers.says_reads(), before + 1);
}

/// Production's figure at a preview's address is said to be production's: raising the previews' would change nothing there
/// (after a rollback the branch's newest build answers there alone).
#[tokio::test]
async fn a_route_says_when_production_runs_at_a_previews_address() {
    let (shop, _) = Shop::on(("srv_a", 512), ("srv_a", 256)).await;
    let newest = shop.built("srv_a", "main").await;
    let (status, back) = authed(&shop.app, Method::POST, "/v1/projects/shop/rollback", None).await;
    assert!(status.is_success(), "{back}");
    let server = id("srv_a");
    let table = table_for(&shop.state, &TeamId::first(), Some(&server)).await.ok().unwrap();
    let project = shop.project.as_str();
    let at = |name: &str| table.routes.iter().find(|route| route.host.starts_with(name)).unwrap();
    let (main, idea) = (at("main--shop"), at("idea--shop"));
    assert_eq!((main.revision.as_str(), main.runs_as_production), (newest.as_str(), true));
    assert_eq!(main.memory_mb.map(NonZeroU64::get), Some(512));
    assert!(!idea.runs_as_production, "a preview's own");
    assert_eq!(table.runs_as_production(project, &newest), Some(true));
    assert_eq!(table.runs_as_production(project, &idea.revision), Some(false));
}
