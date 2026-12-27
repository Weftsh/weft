//! Every loop a control plane starts has its row in `LOOPS`, or its reason for none in `UNCOUNTED`.

use std::collections::BTreeSet;

use weft_adapter_fakes::MemoryChangeFeed;
use weft_adapter_fetch::HttpProbe;

use super::{LOOPS, UNCOUNTED, everything_on, switched};
use crate::changes::Changes;
use crate::config::Config;
use crate::loops::Loops;

/// What is wrong with the loops `started`, if anything: one with no number and no reason, and a row nothing starts.
fn unknown(started: &BTreeSet<&str>) -> Vec<String> {
    let listed = || LOOPS.iter().map(|(name, ..)| *name).chain(UNCOUNTED.iter().map(|(name, _)| *name));
    let mut wrong: Vec<String> = started
        .iter()
        .filter(|name| listed().filter(|one| one == *name).count() != 1)
        .map(|name| {
            format!(
                "the {name} loop is to be in LOOPS, with the trips of one pass, or in UNCOUNTED, with the reason it \
                 needs no number, and not in both"
            )
        })
        .collect();
    wrong.extend(
        listed().filter(|name| !started.contains(name)).map(|name| format!("nothing starts a {name} loop")),
    );
    wrong
}

/// Every loop a control plane starts with every setting on, asked of the loops themselves.
async fn started() -> BTreeSet<&'static str> {
    let config = Config::from_env(|key| match key {
        "WEFT_TOKEN" => Some("made-up-".repeat(8)),
        "WEFT_PUBLIC_URL" => Some("https://cp.weft.test".to_owned()),
        _ => None,
    })
    .unwrap();
    let changes = Changes::shared(MemoryChangeFeed::default()).await.unwrap();
    let state = crate::http::tests::state().with_secret_keys(switched()).with_changes(changes);
    let state = everything_on(state);
    let mut loops = Loops::of(&state, HttpProbe::new().unwrap());
    crate::telemetry::start(&state, crate::telemetry::subscriber().1, &mut loops);
    let mut names = BTreeSet::new();
    // Nobody listens there: a provider asked by a loop that gets its turn refuses the connection.
    let nowhere = "http://127.0.0.1:1";
    for publisher in [
        vec![("WEFT_DNS_LISTEN", "127.0.0.1:0")],
        vec![("WEFT_CLOUDFLARE_TOKEN", "made-up"), ("WEFT_CLOUDFLARE_API_URL", nowhere)],
        vec![
            ("WEFT_ROUTE53_ACCESS_KEY_ID", "made-up"),
            ("WEFT_ROUTE53_SECRET_ACCESS_KEY", "made-up"),
            ("WEFT_ROUTE53_API_URL", nowhere),
        ],
        vec![("WEFT_DIGITALOCEAN_DNS_TOKEN", "made-up"), ("WEFT_DIGITALOCEAN_DNS_API_URL", nowhere)],
    ] {
        let env = |key: &str| publisher.iter().find(|(set, _)| *set == key).map(|(_, to)| (*to).to_owned());
        let mut publishing = Loops::default();
        let answering =
            crate::names_publish::publish_names(&state, &config, env, &mut publishing).await.unwrap();
        assert!(!publishing.names().is_empty(), "{publisher:?} publishes nothing");
        names.extend(publishing.names().into_iter().chain(answering.names()));
    }
    names.extend(loops.names());
    names
}

#[tokio::test]
async fn every_loop_that_is_started_has_a_number_or_a_reason_for_none() {
    let wrong = unknown(&started().await);
    assert!(wrong.is_empty(), "{}", wrong.join("\n"));
}

#[tokio::test]
async fn a_loop_nobody_counted_is_named() {
    let mut loops = Loops::default();
    loops.start("previews' gardener", std::future::pending());
    let mut started = started().await;
    started.extend(loops.names());
    let wrong = unknown(&started);
    assert_eq!(wrong.len(), 1, "{wrong:?}");
    assert!(wrong[0].starts_with("the previews' gardener loop is to be in LOOPS"), "{wrong:?}");
}
