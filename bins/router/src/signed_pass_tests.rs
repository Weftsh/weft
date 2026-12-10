use std::net::SocketAddr;

use weft_adapter_crypto::RouterKey;

use super::*;
use crate::hop::HopKey;

const NOW: u64 = 1_800_000_000;

fn key(dir: &weft_testkit::TempDir, name: &str) -> HopKey {
    HopKey::of(&RouterKey::kept_at(&dir.path().join(name)).unwrap()).unwrap()
}

fn at(address: &str) -> SocketAddr {
    address.parse().unwrap()
}

fn plain() -> Vec<u8> {
    proxy_v2::header(at("198.51.100.7:50000"), at("203.0.113.50:443"))
}

#[test]
fn is_believed_signed_by_the_sending_router_for_this_one() {
    let dir = weft_testkit::TempDir::new("signed-pass");
    let (edge, here) = (key(&dir, "edge"), key(&dir, "here"));
    let header = sign(plain(), &edge, NOW, &here.public_key());
    assert_eq!(check(&header, &edge.public_key(), &here.public_key(), NOW + 30), Ok(()));
    assert_eq!(proxy_v2::read(&header), Ok(Some((header.len(), Some(at("198.51.100.7:50000"))))));
}

#[test]
fn refuses_a_header_with_no_signature() {
    let dir = weft_testkit::TempDir::new("signed-pass-none");
    let (edge, here) = (key(&dir, "edge"), key(&dir, "here"));
    assert_eq!(check(&plain(), &edge.public_key(), &here.public_key(), NOW), Err(NotSigned::Missing));
}

#[test]
fn refuses_a_header_signed_with_any_other_key_such_as_an_apps_on_the_edge_server() {
    let dir = weft_testkit::TempDir::new("signed-pass-other");
    let (edge, here, app) = (key(&dir, "edge"), key(&dir, "here"), key(&dir, "app"));
    let header = sign(plain(), &app, NOW, &here.public_key());
    assert_eq!(check(&header, &edge.public_key(), &here.public_key(), NOW), Err(NotSigned::Forged));
}

#[test]
fn refuses_a_header_signed_for_another_of_the_teams_routers() {
    let dir = weft_testkit::TempDir::new("signed-pass-elsewhere");
    let (edge, here, there) = (key(&dir, "edge"), key(&dir, "here"), key(&dir, "there"));
    let header = sign(plain(), &edge, NOW, &there.public_key());
    assert_eq!(check(&header, &edge.public_key(), &here.public_key(), NOW), Err(NotSigned::Forged));
}

#[test]
fn refuses_a_signed_header_whose_visitor_was_changed() {
    let dir = weft_testkit::TempDir::new("signed-pass-changed");
    let (edge, here) = (key(&dir, "edge"), key(&dir, "here"));
    let mut header = sign(plain(), &edge, NOW, &here.public_key());
    // The visitor's address starts after the fixed sixteen bytes: 198.51.100.7 becomes 198.51.100.8.
    *header.get_mut(19).unwrap() = 8;
    assert_eq!(proxy_v2::read(&header).unwrap().unwrap().1, Some(at("198.51.100.8:50000")));
    assert_eq!(check(&header, &edge.public_key(), &here.public_key(), NOW), Err(NotSigned::Forged));
}

#[test]
fn refuses_a_header_said_more_than_five_minutes_from_now_either_way() {
    let dir = weft_testkit::TempDir::new("signed-pass-stale");
    let (edge, here) = (key(&dir, "edge"), key(&dir, "here"));
    let header = sign(plain(), &edge, NOW, &here.public_key());
    let checked = |now| check(&header, &edge.public_key(), &here.public_key(), now);
    assert_eq!(checked(NOW + 300), Ok(()));
    assert_eq!(checked(NOW - 300), Ok(()));
    assert_eq!(checked(NOW + 301), Err(NotSigned::Stale), "a header kept and sent again later");
    assert_eq!(checked(NOW - 301), Err(NotSigned::Stale));
}

#[test]
fn refuses_an_extension_it_cannot_read() {
    let dir = weft_testkit::TempDir::new("signed-pass-unreadable");
    let (edge, here) = (key(&dir, "edge"), key(&dir, "here"));
    let checked = |value: Vec<u8>| {
        let header = proxy_v2::with_extension(plain(), KIND, |_| value);
        check(&header, &edge.public_key(), &here.public_key(), NOW)
    };
    assert_eq!(checked(Vec::new()), Err(NotSigned::Unreadable), "empty");
    assert_eq!(checked(vec![VERSION, 0, 0]), Err(NotSigned::Unreadable), "cut short");
    let mut later = vec![2];
    later.extend_from_slice(&NOW.to_be_bytes());
    later.extend_from_slice(&[0; 64]);
    assert_eq!(checked(later), Err(NotSigned::Unreadable), "a later layout");
}
