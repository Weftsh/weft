//! What an account at its limit says of the apps that stay (decision 0254): in the list of accounts, which reads no
//! metrics, and in the reason of a hold, in the activity log and the mail.

use weft_domain::{
    ALERT_LEASE, CustomDomain, EmailAddress, MinuteTotals, MoveEvent, ProductionAlias, RevisionStatus,
    ServerLabel, alert_mail,
};
use weft_ports::{AlertStore, DeploymentStore, DomainStore, MINUTE_MS, MetricRow, MetricStore, MoveStore};

use super::*;

impl World {
    /// What `clouds.list` says of each account that has something to say.
    fn stays(&self) -> Vec<(CloudKind, Vec<String>)> {
        let accounts = block_on(self.autoscaling().cloud().accounts()).unwrap();
        block_on(self.autoscaling().stays(&accounts)).unwrap().into_iter().collect()
    }

    /// The same, of the one account the team has.
    fn said(&self) -> Vec<String> {
        self.stays().into_iter().flat_map(|(_, said)| said).collect()
    }

    fn labelled(&self, server: &str, labels: &str) {
        let labels = ServerLabel::parse_set(labels).unwrap();
        assert!(block_on(self.servers.label(&self.team, &id(server), labels)).unwrap());
    }

    fn domain(&self, project: &str, domain: &str) {
        let domain = CustomDomain::parse(domain, &[]).unwrap();
        block_on(self.domains.add(&ProjectId::parse(project).unwrap(), &domain)).unwrap();
    }
}

/// An account at its limit, whose one server and the team's own of 1024 MB are full with two productions each, shop on
/// the team's own among them, and srv_z of 4096 MB is empty.
fn at_its_limit(mode: ScalingMode) -> (World, String) {
    let world = World::new(1024, "1", mode);
    let made = world.made_and_called_in(1024).id.to_string();
    world.full(&made, &["m1", "m2"]);
    world.full("srv_own", &["shop", "docs"]);
    world.calling("srv_z", 4096);
    (world, made)
}

const UNUSED: &str = "srv_z has 100% of its memory free, and nothing can move there.";
const PREVIEWS: &str =
    "srv_z takes only previews. `weft servers label srv_z prod,preview` lets production go there too.";

#[test]
fn says_the_label_and_the_domain_that_keep_apps_and_reads_no_metrics() {
    let (world, _) = at_its_limit(ScalingMode::On);
    assert_eq!(world.said(), Vec::<String>::new(), "an app may go");
    world.labelled("srv_z", "preview");
    assert_eq!(world.said(), [UNUSED, PREVIEWS]);
    world.domain("prj_shop", "www.shop.example");
    world.domain("prj_shop", "shop.example");
    let shop = "shop's production stays on srv_own, because shop.example points at that server's address, and no \
                other server has room for everything on srv_own.";
    assert_eq!(world.said(), [UNUSED, PREVIEWS, shop]);
    assert_eq!((world.metrics.reads(), world.servers.whole_reads()), (0, 0), "nor any other team's apps");
}

/// Drains `server` for a person until it runs no app: whether it did, however far it came.
fn empties(world: &World, server: &str) -> bool {
    let autoscaling = world.autoscaling();
    let moving = autoscaling.moving();
    for _ in 0..10 {
        let Ok(drained) = block_on(moving.drain(server, "ops", &autoscaling.builds())) else { return false };
        let Some(booked) = drained.moving else { return drained.apps == 0 };
        for event in [MoveEvent::Stage, MoveEvent::Switch, MoveEvent::Start, MoveEvent::End] {
            let step = world.servers.advance(&booked.id, event, world.clock.now(), None);
            assert!(block_on(step).unwrap(), "{event:?}");
        }
    }
    panic!("it goes on for ever");
}

/// The words and the drain are held to one another: whatever the other servers have room for and take, the drain the
/// page names empties the server when it is run, and one that would be refused or stop partway is not named.
#[test]
fn names_a_drain_only_where_running_it_empties_the_server() {
    let mut seen = [0, 0];
    for apps in [&["shop"][..], &["docs", "shop"], &["shop", "wiki"], &["docs", "shop", "wiki"]] {
        for (z, labels) in [(256, "prod"), (700, "prod"), (1100, "prod"), (4096, "prod"), (4096, "preview")] {
            for y in [None, Some(600), Some(1200)] {
                let world = World::new(512, "1", ScalingMode::On);
                let made = world.made_and_called_in(512).id.to_string();
                world.full(&made, &["m1"]);
                world.full("srv_own", apps);
                world.domain("prj_shop", "shop.example");
                world.calling("srv_z", z);
                world.labelled("srv_z", labels);
                y.into_iter().for_each(|mb| world.calling("srv_y", mb));
                let said = world.said();
                let of_shop = said.iter().find(|s| s.starts_with("shop's production stays on srv_own"));
                // Another app may go, or the emptiest server is another: nothing is said of shop then.
                let Some(of_shop) = of_shop else { continue };
                let named = of_shop.contains("`weft servers drain srv_own` moves it");
                assert_eq!(named, empties(&world, "srv_own"), "{apps:?}, {z} MB {labels}, {y:?}: {said:?}");
                seen[usize::from(named)] += 1;
            }
        }
    }
    assert!(seen.iter().all(|times| *times >= 3), "both answers were tried: {seen:?}");
}

/// Another server could not get the build of an app from a folder, so a drain would wait for it: the list and the log ask
/// it of every app on the server, also of one that the rule had no need to ask.
#[test]
fn names_no_drain_of_a_server_with_an_app_from_a_folder() {
    let (world, _) = one_from_a_folder();
    world.domain("prj_shop", "shop.example");
    world.domain("prj_docs", "docs.example");
    let docs = "docs's production stays on srv_own, because docs.example points at that server's address, and docs's \
                production was deployed from a folder, so only srv_own has its build.";
    let said = world.said();
    assert_eq!(said[1..], [docs], "every app is pinned, so the rule names none");
    assert!(!empties(&world, "srv_own"), "and the drain is refused");
    world.waiting_build_of(&world.team, "prj_waits", EnvTarget::Production);
    world.labelled("srv_own", "preview");
    block_on(world.servers.list(&world.team)).unwrap().iter().for_each(|s| {
        if s.id != id("srv_own") {
            world.labelled(s.id.as_str(), "preview");
        }
    });
    let held = world.tick().expect("it says that it holds");
    assert!(held.why.contains(docs), "{held:?}");
}

#[test]
fn reads_nothing_of_servers_or_apps_for_an_account_below_its_limit() {
    let world = World::new(1024, "2", ScalingMode::On);
    world.full("srv_own", &["shop", "docs"]);
    world.calling("srv_z", 4096);
    world.labelled("srv_z", "preview");
    let before = world.servers.looks();
    assert_eq!(world.said(), Vec::<String>::new());
    assert_eq!(
        (world.servers.looks() - before, world.servers.apps_asked(), world.metrics.reads()),
        (0, 0, 0)
    );
    world.made_and_called_in(1024);
    world.said();
    assert_eq!(world.servers.looks() - before, 0, "one of two");
}

/// srv_own of 1024 MB is full with docs, deployed from a folder, and shop, and the account's one server, of 4096 MB, is
/// empty: that server.
fn one_from_a_folder() -> (World, String) {
    let world = World::new(1024, "1", ScalingMode::On);
    let made = world.made_and_called_in(4096).id.to_string();
    world.serving("docs", "srv_own", None);
    world.serving("shop", "srv_own", Some("c0ffee"));
    (world, made)
}

const FOLDER: &str = "docs's production was deployed from a folder, so only srv_own has its build. Deploy it from its \
                      repository, and it can move.";

/// Each app the rule names is asked, as a look asks it, until one may go.
#[test]
fn says_what_each_app_that_was_asked_answered() {
    let (world, made) = one_from_a_folder();
    let unused = |share: u32| format!("{made} has {share}% of its memory free, and nothing can move there.");
    assert_eq!(world.said(), Vec::<String>::new(), "shop may go");

    let shop = ProjectId::parse("prj_shop").unwrap();
    let goes = |from: &str, to: &str, events: &[MoveEvent]| {
        let autoscaling = world.autoscaling();
        let moving = autoscaling.moving();
        let production = EnvTarget::Production;
        let booked =
            block_on(moving.relieve(&id(from), &id(to), &shop, production, &autoscaling.builds(), ""))
                .unwrap();
        assert_eq!(world.said(), Vec::<String>::new(), "a move is on its way");
        for event in events {
            let step = world.servers.advance(&booked.as_ref().unwrap().0.id, *event, world.clock.now(), None);
            assert!(block_on(step).unwrap(), "{event:?}");
        }
    };
    goes("srv_own", &made, &[MoveEvent::Cancel]);
    let cancelled = "A move of an app that could go was cancelled in the last 24 hours. Weft may try it again after that.";
    assert_eq!(world.said(), [&unused(100), FOLDER, cancelled]);

    world.clock.advance(Duration::from_secs(24 * 60 * 60));
    world.calling("srv_own", 1024);
    world.calling(&made, 4096);
    assert_eq!(world.said(), Vec::<String>::new(), "shop has rested");

    let arrives = [MoveEvent::Stage, MoveEvent::Switch, MoveEvent::Start, MoveEvent::End];
    goes("srv_own", &made, &arrives);
    let too_big = "No app on srv_own is small enough to make the two more even.";
    assert_eq!(world.said(), [&unused(88), too_big], "docs is not asked: srv_own would be empty");
    goes(&made, "srv_own", &arrives);
    let moved = "The apps that could go moved in the last 24 hours. Weft moves an app to even servers out once a day \
                 at most.";
    assert_eq!(world.said(), [&unused(100), FOLDER, moved]);
}

/// The newest build of its branch came from its repository, and production went back to the folder's: what it serves
/// counts, as it does for the autoscaler.
#[test]
fn asks_of_the_deployment_production_serves_and_not_only_of_the_newest() {
    let (world, _) = one_from_a_folder();
    world.domain("prj_shop", "shop.example");
    assert_eq!(world.said()[1..].last().unwrap(), FOLDER);
    let newest = weft_testkit::deployment_store::revision("rev_new", "prj_docs", RevisionStatus::Ready, 2);
    block_on(world.deployments.add_revision(newest)).unwrap();
    assert_eq!(world.said(), Vec::<String>::new(), "docs may go");
    let mut alias = ProductionAlias::default();
    let folders = RevisionId::parse("rev_docs").unwrap();
    alias.promote(&folders, RevisionStatus::Ready, 0).unwrap();
    block_on(world.deployments.save_alias(&ProjectId::parse("prj_docs").unwrap(), &alias, 0)).unwrap();
    assert_eq!(world.said()[1..].last().unwrap(), FOLDER);
    assert_eq!(world.tick(), None, "nor does the autoscaler move it");
}

/// The autoscaler scales the first account that is not off: only when that one is not on is this said, of the account
/// that would have to be, and of each at its limit where every one is off.
#[test]
fn says_that_autoscaling_is_not_on_alone_whether_or_not_an_app_may_go() {
    let not_on = |kind: &str| {
        vec![format!(
            "Autoscaling is not on in {kind}, so Weft moves nothing. `weft clouds scaling {kind} on` lets it."
        )]
    };
    use CloudKind::{DigitalOcean, Hetzner};
    use ScalingMode::{DryRun, Off, On};
    for mode in [Off, DryRun] {
        let (world, _) = at_its_limit(mode);
        assert_eq!(world.stays(), [(Hetzner, not_on("hetzner"))], "an app may go");
        world.labelled("srv_z", "preview");
        assert_eq!(world.stays(), [(Hetzner, not_on("hetzner"))], "none may");
    }
    let (world, _) = at_its_limit(On);
    world.labelled("srv_z", "preview");
    let autoscaling = world.autoscaling();
    let clouds = autoscaling.cloud();
    let other = FakeCloud::for_token("provider-token").numbered_after(100);
    block_on(clouds.connect(&other, DigitalOcean, "fra1", "1", "provider-token")).unwrap();
    block_on(clouds.create_server(&other, DigitalOcean, &test_release(), None)).unwrap();
    let scaled_as = |digitalocean, hetzner| {
        block_on(clouds.set_scaling(DigitalOcean, digitalocean)).unwrap();
        block_on(clouds.set_scaling(Hetzner, hetzner)).unwrap();
        world.stays().into_iter().map(|(_, said)| said).collect::<Vec<_>>()
    };
    let why = vec![UNUSED.to_owned(), PREVIEWS.to_owned()];
    assert_eq!(scaled_as(Off, On), [why.clone(), why], "the one scaled is on");
    assert_eq!(scaled_as(Off, Off), [not_on("digitalocean"), not_on("hetzner")]);
    let first = block_on(world.clouds.accounts(&world.team)).unwrap()[0].kind;
    let both = not_on(first.as_str());
    assert_eq!(scaled_as(DryRun, DryRun), [both.clone(), both]);
}

/// The hold at the limit says it in the log and the mail, in the same words as the list.
#[test]
fn a_hold_at_the_limit_says_the_same_in_the_log_and_the_mail() {
    let (world, _) = at_its_limit(ScalingMode::On);
    world.confirm_an_address();
    world.labelled("srv_z", "preview");
    world.waiting_build_of(&world.team, "prj_waits", EnvTarget::Production);
    let held = world.tick().expect("it says that it holds");
    assert!(held.what.starts_with("held at the limit of 1 server in hetzner"), "{held:?}");
    let same = format!("; at the limit of 1 server. {UNUSED} {PREVIEWS}");
    assert!(held.why.ends_with(&same), "{}", held.why);
    let mailed = block_on(world.activity.claim_alerts(world.clock.now(), ALERT_LEASE, 10)).unwrap();
    let to = EmailAddress::parse("ops@example.com").unwrap();
    let mails: Vec<String> =
        mailed.iter().map(|alert| alert_mail(&alert.entry, &to, "https://cp.test").text).collect();
    assert!(mails.len() == 1 && mails[0].contains(&same), "{mails:?}");
}

/// A dry run says that it is one, and not a reason that turning it on may take away.
#[test]
fn a_dry_run_that_would_hold_says_that_autoscaling_is_not_on() {
    let (world, _) = at_its_limit(ScalingMode::DryRun);
    world.labelled("srv_z", "preview");
    world.waiting_build_of(&world.team, "prj_waits", EnvTarget::Production);
    let held = world.tick().expect("it says");
    assert!(
        held.what.starts_with("would hold") && held.why.contains(". Autoscaling is not on in"),
        "{held:?}"
    );
    assert!(!held.why.contains("srv_z"), "alone: {held:?}");
}

/// Only metrics tell that srv_z's processors are at work, so only the log says it: for the list an app may go.
#[test]
fn only_the_log_says_that_a_servers_processors_are_at_work() {
    let (world, _) = at_its_limit(ScalingMode::On);
    world.serving("wiki", "srv_z", Some("c0ffee"));
    world.labelled("srv_z", "prod");
    world.clock.advance(Duration::from_secs(60 * 60));
    let servers = block_on(world.servers.list(&world.team)).unwrap();
    servers.iter().for_each(|s| world.calling(s.id.as_str(), s.memory_mb.unwrap()));
    let now = world.clock.now().as_millis();
    let rows = (1..=20).map(|ago| MetricRow {
        minute: now - now % MINUTE_MS - ago * MINUTE_MS,
        revision: "rev_wiki".to_owned(),
        server: "srv_z".to_owned(),
        totals: MinuteTotals { requests: 10, cpu_ms: Some(60_000), ..MinuteTotals::default() },
    });
    let wiki = ProjectId::parse("prj_wiki").unwrap();
    block_on(world.metrics.record(&wiki, rows.collect(), world.clock.now())).unwrap();
    world.waiting_build_of(&world.team, "prj_waits", EnvTarget::Preview);
    let held = world.tick().expect("it says that it holds");
    let at_work = "srv_z has 88% of its memory free, and nothing can move there. srv_z's processors are at work, so no \
                   app moves there until they are quiet.";
    assert!(held.why.ends_with(at_work), "{held:?}");
    assert_eq!(world.said(), Vec::<String>::new());
}
