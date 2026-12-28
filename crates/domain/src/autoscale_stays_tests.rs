//! Each reason an app stays for while its account is at the limit, in the words a team reads (decision 0254).

use super::*;
use crate::autoscale::PoolState;
use crate::autoscale_even::tests::{app, holding, id, pool, project};
use crate::connect::Arch;
use crate::moves::MoveCause;
use crate::placement::ServerLabel;
use crate::spreads::{Spread, SpreadPhase};
use crate::time::Timestamp;
use EnvTarget::{Preview, Production};

/// `name`'s production or its previews, named as people call them.
fn called(name: &str, environment: EnvTarget) -> AppLoad {
    let what = if environment == Production { "production" } else { "previews" };
    AppLoad { name: format!("{name}'s {what}"), ..app(name, environment) }
}

fn over(why: PassedOver, app: AppLoad) -> AppLoad {
    AppLoad { passed_over: Some(why), ..app }
}

fn pinned(app: AppLoad) -> AppLoad {
    AppLoad { movable: false, pinned_by: Some("shop.example".to_owned()), ..app }
}

/// srv_1 of 4096 MB with `apps`, and srv_3 of 4096 MB with a production of its own: 88% of its memory is free.
fn uneven(apps: Vec<AppLoad>) -> Pool {
    let there = vec![called("wiki", Production)];
    pool(vec![holding("srv_1", 4096, apps), holding("srv_3", 4096, there)])
}

fn labelled(mut pool: Pool, labels: &str) -> Pool {
    pool.servers[1].labels = ServerLabel::parse_set(labels).unwrap();
    pool
}

fn said(pool: &Pool) -> Vec<String> {
    stays(&ScalingPolicy::default(), pool, None)
}

const UNUSED: &str = "srv_3 has 88% of its memory free, and nothing can move there.";

/// `pool` says what is unused, then `reasons`.
#[track_caller]
fn says(pool: &Pool, reasons: &[&str]) {
    assert_eq!(said(pool), [&[UNUSED], reasons].concat());
}

const DOMAIN: &str = "shop's production stays on srv_1, because shop.example points at that server's address. \
                      `weft servers drain srv_1` moves it, and says which record to change.";

/// `count` productions, each as `like` makes it of its name.
fn many(count: usize, like: impl Fn(AppLoad) -> AppLoad) -> Vec<AppLoad> {
    (1..=count).map(|i| like(called(&format!("app{i}"), Production))).collect()
}

#[test]
fn a_custom_domain_keeps_a_production_and_a_drain_moves_it() {
    let shop = AppLoad { memory_mb: 1024, ..called("shop", Production) };
    let mut apps = many(2, pinned);
    apps.push(pinned(shop));
    says(&uneven(apps), &[DOMAIN]);
}

/// A drain takes every app off the server, so it is named only where each of them has somewhere to go, in the order a
/// drain takes them: a later app that fits nowhere stops it once those before it have moved.
#[test]
fn a_drain_that_would_not_empty_the_server_is_not_named_and_what_it_lacks_is() {
    let because =
        "shop's production stays on srv_1, because shop.example points at that server's address, and ";
    let lacks = |pool: &Pool, what: &str| assert_eq!(said(pool)[1..], [format!("{because}{what}")]);
    let shop = || pinned(called("shop", Production));
    let of = |memory_mb, app: AppLoad| AppLoad { memory_mb, ..app };
    let to = |total, apps| pool(vec![holding("srv_1", 4096, apps), holding("srv_3", total, vec![])]);

    let room = "no other server has room for everything on srv_1.";
    lacks(&to(2048, vec![of(3000, shop())]), room);
    let later = of(1800, over(PassedOver::Moved, called("wiki", Production)));
    let both = to(2048, vec![shop(), later]);
    assert!(
        said(&both)[1..].contains(&format!("{because}{room}")),
        "shop would move, and wiki not: {both:?}"
    );
    let mut two = both.clone();
    two.servers.push(holding("srv_4", 2048, vec![]));
    assert!(said(&two)[1..].contains(&DOMAIN.to_owned()), "one on each: {:?}", said(&two));
    two.servers[2].state = PoolState::Draining;
    assert_eq!(said(&two), said(&both), "one that is draining takes none");

    let full = vec![of(2048, shop())];
    lacks(&labelled(to(4096, full.clone()), "preview"), "no other server takes productions.");
    let mut previews = full.clone();
    previews.push(called("docs", Preview));
    let said_of_both = said(&labelled(to(4096, previews), "prod"));
    assert!(
        said_of_both[1..].contains(&format!("{because}no other server takes previews.")),
        "{said_of_both:?}"
    );

    let mut other = to(4096, full.clone());
    other.servers[0].arch = Some(Arch::X86_64);
    other.servers[1].arch = Some(Arch::Aarch64);
    lacks(&other, "a drain would take apps to srv_3, which has another kind of processor.");

    let folder = |app| over(PassedOver::Folder, app);
    let its = "shop's production was deployed from a folder, so only srv_1 has its build.";
    lacks(&to(4096, vec![of(2048, folder(shop()))]), its);
    let mut beside = full;
    beside.push(folder(called("docs", Preview)));
    let said_beside = said(&to(4096, beside));
    let docs = "docs's previews were deployed from a folder, so only srv_1 has their build.";
    assert!(said_beside[1..].contains(&format!("{because}{docs}")), "{said_beside:?}");
}

/// What the Servers page is shown with in `dashboard/clouds.feature`: a third server that takes the apps, not far enough
/// from the first for the rule to move one there.
/// A person's drain takes an app to an agent from before memory settings with what that holds it to (decision 0257).
#[test]
fn a_drain_counts_each_app_with_what_it_needs_on_the_server_it_goes_to() {
    let of = |memory_mb, app: AppLoad| AppLoad { memory_mb, ..app };
    let left = |app: AppLoad, to: Vec<PoolServer>| {
        let pool = pool([vec![holding("srv_1", 4096, vec![app, called("wiki", Production)])], to].concat());
        in_the_way(&pool, &pool.servers[0]).is_some()
    };
    let newer = |total| holding("srv_3", total, vec![]);
    let older = |total| PoolServer { takes_memory: false, ..newer(total) };
    let (large, small) = (of(2048, called("shop", Production)), of(128, called("shop", Production)));
    let alone = pool(vec![holding("srv_1", 4096, vec![large.clone()]), older(600)]);
    assert_eq!(in_the_way(&alone, &alone.servers[0]), None, "it goes there with 512");
    assert!(!left(large.clone(), vec![older(1024)]), "512 each");
    assert!(left(large.clone(), vec![older(1023)]), "shop took 512 there, and wiki needs as much");
    assert!(left(large, vec![newer(2048)]), "shop took all of it");
    assert!(!left(small.clone(), vec![newer(640)]), "128 and 512");
    assert!(left(small, vec![older(640)]), "512 each");
}

#[test]
fn names_the_drain_beside_a_label_where_a_third_server_takes_the_apps() {
    let docs = AppLoad { memory_mb: 1024, ..called("docs", Production) };
    let shop = AppLoad { memory_mb: 1024, ..pinned(called("shop", Production)) };
    let mut three = labelled(uneven(vec![docs, shop]), "preview");
    three.servers.push(holding("srv_2", 4096, many(3, |app| app)));
    let label =
        "srv_3 takes only previews. `weft servers label srv_3 prod,preview` lets production go there too.";
    says(&three, &[DOMAIN, label]);
}

/// No move takes a production to a server that runs a spread of it, and a spread on the server that drains only ends.
#[test]
fn a_drain_asks_of_spreads_as_it_does_when_it_is_run() {
    let shop = AppLoad { memory_mb: 2048, ..pinned(called("shop", Production)) };
    let mut spread =
        uneven(vec![shop, AppLoad { spread: true, movable: false, ..called("docs", Production) }]);
    spread.servers[1].memory_total_mb = 2600;
    spread.servers[1].memory_reserved_mb = 256;
    assert!(said(&spread)[1..].contains(&DOMAIN.to_owned()), "{:?}", said(&spread));
    let mut on_the_way = uneven(vec![pinned(called("blog", Production)), pinned(called("shop", Production))]);
    on_the_way.servers[0].load.apps[1].memory_mb = 1536;
    on_the_way.servers[0].memory_reserved_mb = 2048;
    on_the_way.spreads = vec![Spread {
        project: project("blog"),
        team: crate::ids::TeamId::first(),
        server: id("srv_3"),
        memory_mb: 0,
        phase: SpreadPhase::Leaving,
        made_at: Timestamp::from_millis(1),
        left_at: None,
    }];
    let words = said(&on_the_way);
    assert!(words[1].ends_with("and no other server has room for everything on srv_1."), "{words:?}");
}

#[test]
fn a_label_keeps_productions_out_and_the_sentence_keeps_the_labels_there_are() {
    let full = uneven(many(4, |app| app));
    let words = |labels: &str| {
        format!(
            "srv_3 takes only previews. `weft servers label srv_3 {labels}` lets production go there too."
        )
    };
    says(&labelled(full.clone(), "preview"), &[&words("prod,preview")]);
    says(&labelled(full, "preview,build"), &[&words("prod,preview,build")]);
}

#[test]
fn a_label_keeps_previews_out() {
    let previews = (1..=8).map(|i| called(&format!("app{i}"), Preview)).collect();
    says(
        &labelled(uneven(previews), "prod"),
        &["srv_3 takes only production. `weft servers label srv_3 prod,preview` lets previews go there too."],
    );
}

#[test]
fn a_server_that_only_builds_takes_neither_and_is_said_once() {
    let mut apps = many(3, |app| app);
    apps.extend([called("shop", Preview), called("docs", Preview)]);
    says(
        &labelled(uneven(apps), "build"),
        &["srv_3 only builds. `weft servers label srv_3 prod,preview,build` lets apps go there too."],
    );
}

#[test]
fn an_app_from_a_folder_stays_with_its_build() {
    let docs = |environment| AppLoad { memory_mb: 768, ..called("docs", environment) };
    let with = |app| {
        let mut apps = many(3, |app| over(PassedOver::Folder, app));
        apps.push(over(PassedOver::Folder, app));
        uneven(apps)
    };
    says(
        &with(docs(Production)),
        &["docs's production was deployed from a folder, so only srv_1 has its build. Deploy it from its \
           repository, and it can move."],
    );
    says(
        &with(docs(Preview)),
        &[
            "docs's previews were deployed from a folder, so only srv_1 has their build. Deploy them from their \
           repository, and they can move.",
        ],
    );
}

const MOVED: &str = "The apps that could go moved in the last 24 hours. Weft moves an app to even servers out once a \
                     day at most.";

/// One whose old server still forwards to it moved moments ago.
#[test]
fn an_app_that_moved_lately_rests() {
    says(&uneven(many(4, |app| over(PassedOver::Moved, app))), &[MOVED]);
    says(&uneven(many(4, |app| AppLoad { movable: false, ..app })), &[MOVED]);
}

#[test]
fn an_app_whose_deploy_waits_for_memory_is_named_with_its_server() {
    let waiting = |app| over(PassedOver::WaitsForMemory, AppLoad { movable: false, memory_mb: 512, ..app });
    let of = |environment| ["docs", "shop", "site", "wiki"].map(|name| waiting(called(name, environment)));
    let more = "waits for more memory than srv_1 has for";
    let production = format!("docs's production stays on srv_1, because its next deploy {more} it.");
    says(&uneven(of(Production).to_vec()), &[&production]);
    let previews = format!("docs's previews stay on srv_1, because their next deploy {more} them.");
    says(&uneven(of(Preview).to_vec()), &[&previews]);
}

#[test]
fn a_move_that_was_cancelled_is_not_said_to_have_happened() {
    says(
        &uneven(many(4, |app| over(PassedOver::Cancelled, app))),
        &[
            "A move of an app that could go was cancelled in the last 24 hours. Weft may try it again after that.",
        ],
    );
}

#[test]
fn another_kind_of_processor_runs_no_build_from_there() {
    let mut full = uneven(many(4, |app| app));
    full.servers[0].arch = Some(Arch::X86_64);
    full.servers[1].arch = Some(Arch::Aarch64);
    says(&full, &["srv_3 has another kind of processor than srv_1, so builds from there do not run on it."]);
}

const TOO_BIG: &str = "No app on srv_1 is small enough to make the two more even.";

/// No room there, the emptier one would be the fuller, and the warm spare's room would go.
#[test]
fn an_app_that_is_too_big_for_any_reason_reads_the_same() {
    let of = |memory_mb| AppLoad { memory_mb, ..called("shop", Production) };
    says(&uneven(vec![of(3700)]), &[TOO_BIG]);
    says(&uneven(vec![of(3000)]), &[TOO_BIG]);
    let there = AppLoad { memory_mb: 120, ..called("wiki", Production) };
    let here = vec![of(380), AppLoad { memory_mb: 520, ..called("docs", Production) }];
    let spare = pool(vec![holding("srv_1", 1000, here), holding("srv_3", 1000, vec![there])]);
    assert!(far_apart(&ScalingPolicy::default(), &spare).is_some());
    assert_eq!(said(&spare)[1..], [TOO_BIG]);
}

/// "No app is small enough" would be wrong beside one that is, and that something else keeps.
#[test]
fn says_that_no_app_is_small_enough_only_where_none_is() {
    let big = AppLoad { memory_mb: 2600, ..called("docs", Production) };
    says(&uneven(vec![big, pinned(called("shop", Production))]), &[DOMAIN]);
}

#[test]
fn processors_at_work_keep_apps_away_until_they_are_quiet() {
    let mut full = uneven(many(4, |app| app));
    full.servers[1].load.cpu_ms = vec![Some(110_000); 15];
    says(&full, &["srv_3's processors are at work, so no app moves there until they are quiet."]);
}

/// Whether an app is left to move, or not: with autoscaling on, what would keep it may be something else.
#[test]
fn autoscaling_that_is_not_on_is_said_alone() {
    let hetzner = |pool: &Pool| stays(&ScalingPolicy::default(), pool, Some(CloudKind::Hetzner));
    let words =
        "Autoscaling is not on in hetzner, so Weft moves nothing. `weft clouds scaling hetzner on` lets it.";
    assert_eq!(hetzner(&uneven(many(4, |app| app))), [words]);
    assert_eq!(hetzner(&uneven(many(4, pinned))), [words]);
    assert_eq!(hetzner(&uneven(many(2, |app| app))), Vec::<String>::new(), "no two are far apart");
}

#[test]
fn says_nothing_while_an_app_may_go_or_is_on_its_way_or_no_two_servers_are_far_apart() {
    let nothing = Vec::<String>::new();
    let mut apps = many(4, pinned);
    assert_eq!(said(&uneven(many(2, pinned))), nothing, "25% and 12%");
    let moving = Pool { under_way: vec![MoveCause::Drain], ..uneven(apps.clone()) };
    assert_eq!(said(&moving), nothing, "a move is under way");
    assert_eq!(stays(&ScalingPolicy::default(), &moving, Some(CloudKind::Vultr)), nothing);
    apps.push(called("blog", Production));
    assert_eq!(said(&uneven(apps)), nothing, "blog may go");
}

/// A spread never moves, and nobody can change that: what is unused may then stand alone.
#[test]
fn says_no_reason_for_a_spread() {
    says(&uneven(many(4, |app| AppLoad { spread: true, movable: false, ..app })), &[]);
    let mut there = uneven(many(4, |app| over(PassedOver::Moved, app)));
    let shop = AppLoad { memory_mb: 2048, ..called("shop", Production) };
    there.servers[0].load.apps = vec![shop];
    there.spreads = vec![Spread {
        project: project("shop"),
        team: crate::ids::TeamId::first(),
        server: id("srv_3"),
        memory_mb: 512,
        phase: SpreadPhase::Serving,
        made_at: Timestamp::from_millis(1),
        left_at: None,
    }];
    says(&there, &[]);
}

/// Three at most, the one that holds the most memory first, whichever server its apps are on; and a server that is not
/// far from the emptiest one gives none.
#[test]
fn says_the_three_reasons_that_hold_the_most_memory_the_most_first() {
    let gb = |app: AppLoad| AppLoad { memory_mb: 1024, ..app };
    let mut first = many(3, |app| over(PassedOver::Moved, app));
    first.push(over(PassedOver::Folder, gb(called("docs", Production))));
    first.push(over(PassedOver::Cancelled, called("b", Preview)));
    let second = vec![
        over(PassedOver::Moved, gb(called("c", Production))),
        pinned(called("blog", Production)),
        pinned(gb(called("shop", Production))),
    ];
    let level = vec![over(PassedOver::Cancelled, gb(called("d", Production)))];
    let servers = vec![
        holding("srv_1", 4096, first),
        holding("srv_2", 4096, second),
        holding("srv_3", 4096, vec![called("wiki", Production)]),
        holding("srv_4", 4096, level),
    ];
    says(
        &pool(servers),
        &[
            MOVED,
            &DOMAIN.replace("srv_1", "srv_2"),
            "docs's production was deployed from a folder, so only srv_1 has its build. Deploy it from its \
             repository, and it can move.",
        ],
    );
}

/// Of apps that set aside as much, the one with the lowest id is named, whichever server is looked at first.
#[test]
fn names_the_app_with_the_lowest_id_of_those_as_big() {
    let on = |server: &str, name: &str| holding(server, 1024, vec![pinned(called(name, Production))]);
    let servers = vec![on("srv_1", "shop"), on("srv_2", "blog"), holding("srv_3", 1024, vec![])];
    let words = said(&pool(servers));
    assert_eq!(words[0], "srv_3 has 100% of its memory free, and nothing can move there.");
    assert!(words[1].starts_with("blog's production stays on srv_2, because "), "{words:?}");
}
