//! One team's webhooks beside another's, and one endpoint's beside the next: what is slow, full or unreadable is
//! nobody else's to wait for, and an event told again is queued once.

use weft_domain::{
    MOST_WEBHOOK_DELIVERIES_WAITING, WEBHOOK_LEASE, WebhookDeliveryStatus, WebhookEndpoint, WebhookEventType,
};
use weft_ports::Clock;
use weft_testkit::block_on;

use super::super::deliver::PER_PASS;
use super::{ShownSecret, WHEN, World, create, team};
use crate::webhooks::{Happened, WebhooksError};

fn create_for(world: &World, name: &str) -> ShownSecret {
    let events = [WebhookEventType::DeploySucceeded];
    let url = format!("https://hooks.example.com/{name}");
    block_on(world.webhooks().create(&team(name), &url, &events, true)).unwrap()
}

/// Tells `name`'s webhooks that `about` was deployed; how many it was queued for.
fn emit(world: &World, name: &str, about: &str) -> usize {
    block_on(world.webhooks().emit(&team(name), WebhookEventType::DeploySucceeded, about, "{}")).unwrap()
}

/// Has as many wait for `hook` as may, with those that do already.
fn fill(world: &World, hook: &ShownSecret) {
    let WebhookEndpoint { id, team, .. } = &hook.endpoint;
    let waiting = block_on(world.webhooks().deliveries(team, id)).unwrap().len();
    for _ in waiting..MOST_WEBHOOK_DELIVERIES_WAITING {
        block_on(world.webhooks().test(team, id, None)).unwrap();
    }
}

fn kept(world: &World, hook: &ShownSecret) -> WebhookEndpoint {
    block_on(world.webhooks().get(&hook.endpoint.team, &hook.endpoint.id)).unwrap().unwrap()
}

fn urls(world: &World) -> Vec<String> {
    world.poster.posts().into_iter().map(|post| post.url).collect()
}

/// A team that asked for tests in a loop had every pass for itself, and no other team's event was sent.
#[test]
fn a_team_with_much_waiting_holds_up_no_other_team() {
    let world = World::at(WHEN);
    let busy = create_for(&world, "team_a");
    for _ in 0..PER_PASS * 3 {
        block_on(world.webhooks().test(&team("team_a"), &busy.endpoint.id, None)).unwrap();
    }
    create_for(&world, "team_b");
    emit(&world, "team_b", "rev_1");
    let pass = block_on(world.webhooks().deliver()).unwrap();
    assert_eq!((pass.sent, pass.is_full()), (PER_PASS, true));
    assert_eq!(urls(&world).iter().filter(|url| url.ends_with("team_b")).count(), 1);
}

/// One endpoint that did not read ended the pass before it kept the ends of the deliveries beside it, each already
/// POSTed: they were POSTed again every two minutes.
#[test]
fn an_endpoint_that_does_not_read_costs_the_deliveries_beside_it_nothing() {
    let world = World::at(WHEN);
    let broken = create_for(&world, "team_a");
    let well = create_for(&world, "team_b");
    for name in ["team_a", "team_b"] {
        assert_eq!(emit(&world, name, "rev_1"), 1);
    }
    world.store.make_unreadable(&broken.endpoint.id);
    let pass = block_on(world.webhooks().deliver()).unwrap();
    assert_eq!((pass.sent, pass.retrying), (1, 1));
    world.clock.advance(WEBHOOK_LEASE);
    block_on(world.webhooks().deliver()).unwrap();
    assert_eq!(urls(&world), ["https://hooks.example.com/team_b"], "once, and never again");
    let sent = block_on(world.webhooks().deliveries(&team("team_b"), &well.endpoint.id)).unwrap();
    assert_eq!(sent.first().unwrap().status, WebhookDeliveryStatus::Succeeded);
}

/// A report whose answer was lost is sent again: the event was then queued twice, under two names.
#[test]
fn an_event_told_again_is_queued_once_and_another_of_its_kind_is_its_own() {
    let world = World::at(WHEN);
    let hook = create_for(&world, "team_a");
    let queued = ["rev_1", "rev_1", "rev_2"].map(|about| emit(&world, "team_a", about));
    assert_eq!(queued, [1, 0, 1]);
    let queued = block_on(world.webhooks().deliveries(&team("team_a"), &hook.endpoint.id)).unwrap();
    let names: Vec<_> = queued.iter().map(|row| row.msg_id.as_str()).collect();
    assert_eq!(names, ["msg_deploy_succeeded_rev_2", "msg_deploy_succeeded_rev_1"]);
}

/// Told of many teams' at once, as every look tells it: each team hears of its own, once, and what cannot be queued is
/// answered after the rest was.
#[test]
fn what_happened_to_many_teams_is_queued_once_for_each_ones_own_webhooks() {
    let world = World::at(WHEN);
    let hooks = ["team_a", "team_b"].map(|name| (name, create_for(&world, name)));
    let happened = |name: &str, about: &str| Happened {
        team: team(name),
        about: about.to_owned(),
        data_json: format!(r#"{{"of":"{about}"}}"#),
    };
    let all = [
        happened("team_b", "b1"),
        happened("team_a", "a1"),
        happened("team_none", "n1"),
        happened("team_a", "a2"),
    ];
    let emit =
        |all: &[Happened]| block_on(world.webhooks().emit_missing(WebhookEventType::DeploySucceeded, all));
    assert_eq!([&all[..2], &all, &all].map(emit), [Ok(2), Ok(1), Ok(0)]);
    let has = |of: &(&str, ShownSecret)| -> Vec<String> {
        let rows = block_on(world.webhooks().deliveries(&team(of.0), &of.1.endpoint.id)).unwrap();
        rows.into_iter().map(|row| row.payload.split_once("data").unwrap().1.to_owned()).collect()
    };
    let data = |about: &str| format!(r#"":{{"of":"{about}"}}}}"#);
    assert_eq!(hooks.each_ref().map(has), [vec![data("a2"), data("a1")], vec![data("b1")]]);

    let too_long = happened("team_a", &"a".repeat(200));
    assert!(matches!(emit(&[too_long, happened("team_b", "b2")]), Err(WebhooksError::Id(_))));
    assert_eq!(has(&hooks[1]), [data("b2"), data("b1")], "one that has no id holds up no other");
}

#[test]
fn a_test_is_refused_while_too_many_wait_and_taken_once_one_is_sent() {
    let world = World::at(WHEN);
    let hook = create_for(&world, "team_a");
    let test = || block_on(world.webhooks().test(&team("team_a"), &hook.endpoint.id, None));
    fill(&world, &hook);
    assert_eq!(test(), Err(WebhooksError::Full));
    assert_eq!(kept(&world, &hook), hook.endpoint, "whoever asked was told: the webhook says nothing of it");
    assert_eq!(emit(&world, "team_a", "rev_1"), 0, "and an event is not kept either");
    block_on(world.webhooks().deliver()).unwrap();
    test().unwrap();
}

/// Only the control plane's log said so, and whoever repaired the receiver took its events for complete.
#[test]
fn an_event_left_out_is_kept_on_its_webhook_whichever_way_it_was_told() {
    let world = World::at(WHEN);
    let [full, beside] = ["a", "b"].map(|path| create(&world, &format!("https://hooks.example.com/{path}")));
    let (a, event) = (team("team_a"), WebhookEventType::DeploySucceeded);
    assert_eq!(emit(&world, "team_a", "rev_before"), 2);
    fill(&world, &full);
    let told = |missing: bool, about: &str| {
        let happened = Happened { team: a.clone(), about: about.into(), data_json: "{}".into() };
        if missing {
            block_on(world.webhooks().emit_missing(event, &[happened]))
        } else {
            block_on(world.webhooks().emit(&a, event, about, "{}"))
        }
    };
    for (missing, about) in [(false, "rev_1"), (true, "rev_2")] {
        world.clock.advance(WEBHOOK_LEASE);
        let before = kept(&world, &full);
        assert_eq!(told(missing, "rev_before"), Ok(0));
        assert_eq!(
            block_on(world.webhooks().emit(&a, WebhookEventType::ServerOffline, "srv_1", "{}")),
            Ok(0)
        );
        assert_eq!(
            kept(&world, &full),
            before,
            "one it has, and one it does not listen for, are not left out"
        );
        assert_eq!(told(missing, about), Ok(1), "the webhook beside it is queued the event");
        let now = Some(world.clock.now());
        assert_eq!(kept(&world, &full), WebhookEndpoint { left_out_at: now, ..full.endpoint.clone() });
        assert_eq!(kept(&world, &beside), beside.endpoint);
    }
}

#[test]
fn a_time_that_cannot_be_kept_is_answered_once_every_other_webhook_is_queued_the_event() {
    let world = World::at(WHEN);
    let [full, beside] = ["a", "b"].map(|path| create(&world, &format!("https://hooks.example.com/{path}")));
    fill(&world, &full);
    world.store.refuse_left_out();
    let (a, event) = (team("team_a"), WebhookEventType::DeploySucceeded);
    let missed = [Happened { team: a.clone(), about: "rev_2".into(), data_json: "{}".into() }];
    let told = [
        block_on(world.webhooks().emit(&a, event, "rev_1", "{}")),
        block_on(world.webhooks().emit_missing(event, &missed)),
    ];
    assert!(told.iter().all(|one| matches!(one, Err(WebhooksError::Store(_)))), "{told:?}");
    assert_eq!(block_on(world.webhooks().deliveries(&a, &beside.endpoint.id)).unwrap().len(), 2);
}
