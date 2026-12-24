//! `domains.feature`, where each custom domain stands (decision 0098): DNS as a visitor's resolver finds it and the
//! certificates HTTPS answers with, both in memory, and what the CLI says of them.

use std::net::IpAddr;
use std::sync::Arc;
use std::time::Duration;

use cucumber::{given, then, when};
use weft_adapter_fakes::{MemoryCertificates, MemoryResolver};
use weft_domain::Resolved;

use super::projects::weft;
use crate::world::{TOKEN, Weft};

fn resolver(world: &Weft) -> &Arc<MemoryResolver> {
    world.resolver.as_ref().expect("the control plane is not running")
}

fn certificates(world: &Weft) -> &Arc<MemoryCertificates> {
    world.certificates.as_ref().expect("the control plane is not running")
}

#[given(regex = r#"^DNS points "([^"]+)" at "([^"]+)"$"#)]
#[when(regex = r#"^DNS points "([^"]+)" at "([^"]+)"$"#)]
async fn dns_points_at_a_name(world: &mut Weft, domain: String, name: String) {
    let name = super::hosts::scoped_host(world, &name).await;
    resolver(world).answer(&domain, Resolved { aliases: vec![name], addresses: Vec::new() });
}

#[given(regex = r#"^DNS points "([^"]+)" at ([0-9a-f.:]+)$"#)]
#[when(regex = r#"^DNS points "([^"]+)" at ([0-9a-f.:]+)$"#)]
fn dns_points_at_an_address(world: &mut Weft, domain: String, address: IpAddr) {
    resolver(world).answer(&domain, Resolved { aliases: Vec::new(), addresses: vec![address] });
}

#[given(regex = r#"^DNS gives no answer for "([^"]+)": "([^"]+)"$"#)]
fn dns_gives_no_answer(world: &mut Weft, domain: String, why: String) {
    resolver(world).fail(&domain, &why);
}

/// Makes the record the last command said to make, "TXT <name> <value> at the DNS provider for <zone>", at its zone.
#[when("DNS holds the TXT record it said to make")]
fn dns_holds_the_record(world: &mut Weft) {
    let last = world.last();
    let said: Vec<&str> = last.stderr.split_whitespace().collect();
    let after = |word: &str, by: usize| {
        let at = said
            .iter()
            .position(|said| *said == word)
            .unwrap_or_else(|| panic!("no {word}: {}", last.stderr));
        said.get(at + by).copied().unwrap_or_default()
    };
    let (name, value, zone) = (after("TXT", 1), after("TXT", 2), after("provider", 2).trim_end_matches(','));
    let host = format!("{name}.{zone}");
    resolver(world).answer_txt(&host, &[value]);
}

/// The listing answers with what was last known and has the domain looked at on the side, which nothing tells of but the
/// resolver: it was asked, and in memory the rest of the look is done in the same turn.
#[when("20 seconds pass and the projects are listed once")]
async fn listed_once_later(world: &mut Weft) {
    world.clock.as_ref().expect("the control plane is not running").advance(Duration::from_secs(20));
    let asked = resolver(world).asked().len();
    let outcome = weft(world, "weft projects list", TOKEN).await;
    assert_eq!(outcome.code, 0, "{outcome:?}");
    let looked = async {
        while resolver(world).asked().len() == asked {
            tokio::time::sleep(Duration::from_millis(5)).await;
        }
    };
    tokio::time::timeout(Duration::from_secs(10), looked).await.expect("the domain was not looked at again");
}

#[when(regex = r#"^HTTPS at ([0-9a-f.:]+) answers with a certificate for "([^"]+)"$"#)]
fn https_answers(world: &mut Weft, address: IpAddr, domain: String) {
    certificates(world).serve(address, &[domain.as_str()]);
}

#[then(regex = r#"^no HTTPS check was made at ([0-9a-f.:]+)$"#)]
fn no_https_check(world: &mut Weft, address: IpAddr) {
    let asked = certificates(world).asked();
    assert!(asked.iter().all(|(_, at)| *at != address), "HTTPS was asked at {address}: {asked:?}");
}

#[then(
    regex = r#"^`(weft domains list [^`]+)` shows "(waiting|elsewhere|certificate|live|http|unchecked|cloudflare)" for "([^"]+)"$"#
)]
async fn the_list_shows_where_it_stands(world: &mut Weft, command: String, status: String, domain: String) {
    let outcome = weft(world, &command, TOKEN).await;
    assert_eq!(outcome.code, 0, "{outcome:?}");
    let row = |line: &str| {
        let mut words = line.split_whitespace();
        (words.next() == Some(domain.as_str())) && (words.next() == Some(status.as_str()))
    };
    assert!(outcome.stdout.lines().any(row), "no row says {domain} is {status}: {}", outcome.stdout);
    world.last = Some(outcome);
}

#[then(regex = r#"^the JSON has "([^"]+)" "([^"]+)" and "([^"]+)" "([^"]+)" for "([^"]+)"$"#)]
fn the_json_has_for(
    world: &mut Weft,
    key: String,
    value: String,
    other: String,
    also: String,
    domain: String,
) {
    let printed = &world.last().stdout;
    let json: serde_json::Value = serde_json::from_str(printed).expect("the command printed no JSON");
    let domains = json["domains"].as_array().expect("the JSON lists no domains");
    let found = domains.iter().find(|d| d["domain"] == domain.as_str()).expect("the JSON lacks the domain");
    assert_eq!(found[key.as_str()], value.as_str(), "{found}");
    assert_eq!(found[other.as_str()], also.as_str(), "{found}");
}
