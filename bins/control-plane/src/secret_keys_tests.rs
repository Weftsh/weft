use std::collections::HashMap;

use weft_application::key_ring::KeyPhase;
use weft_ports::{KeyId, MessageAuth, Sealer, Signer};

use super::{BEFORE, LOST, NEXT, SecretKeyError, SecretKeys};

const OLD: &str = "1111111111111111111111111111111111111111111111111111111111111111";
const NEW: &str = "2222222222222222222222222222222222222222222222222222222222222222";

fn keys(key: Option<&str>, beside: &[(&str, &str)]) -> Result<Option<SecretKeys>, SecretKeyError> {
    let env: HashMap<String, String> =
        beside.iter().map(|(name, value)| ((*name).to_owned(), (*value).to_owned())).collect();
    SecretKeys::from_env(key, |name| env.get(name).cloned())
}

fn held(key: &str, beside: &[(&str, &str)]) -> SecretKeys {
    keys(Some(key), beside).unwrap().unwrap()
}

#[test]
fn without_a_secret_key_there_is_nothing_to_hold() {
    assert!(keys(None, &[]).unwrap().is_none());
    assert!(keys(None, &[(NEXT, "")]).unwrap().is_none());
}

#[test]
fn refuses_a_key_beside_no_secret_key() {
    assert_eq!(keys(None, &[(NEXT, NEW)]).unwrap_err(), SecretKeyError::Alone(NEXT));
    assert_eq!(keys(None, &[(BEFORE, OLD)]).unwrap_err(), SecretKeyError::Alone(BEFORE));
}

#[test]
fn refuses_the_next_key_and_the_one_before_at_once() {
    assert_eq!(keys(Some(NEW), &[(NEXT, OLD), (BEFORE, OLD)]).unwrap_err(), SecretKeyError::Both);
}

#[test]
fn refuses_a_key_beside_itself() {
    assert_eq!(keys(Some(OLD), &[(NEXT, OLD)]).unwrap_err(), SecretKeyError::Same(NEXT));
    assert_eq!(keys(Some(OLD), &[(BEFORE, &OLD.to_uppercase())]).unwrap_err(), SecretKeyError::Same(BEFORE));
}

#[test]
fn names_the_key_that_is_not_one() {
    assert_eq!(keys(Some(OLD), &[(NEXT, "abc")]).unwrap_err(), SecretKeyError::Malformed(NEXT));
    assert_eq!(keys(Some("abc"), &[]).unwrap_err(), SecretKeyError::Malformed("WEFT_SECRET_KEY"));
    assert!(SecretKeyError::Malformed(BEFORE).to_string().starts_with("WEFT_SECRET_KEY_BEFORE must be 64"));
}

#[test]
fn a_secret_key_alone_is_settled() {
    let keys = held(OLD, &[]);
    assert_eq!(keys.phase(), KeyPhase::Settled);
    assert_eq!(keys.sealer.ids().len(), 1);
    assert!(!keys.lost);
}

#[test]
fn accepting_seals_under_its_own_key_and_opens_under_the_next() {
    let accepting = held(OLD, &[(NEXT, NEW)]);
    assert_eq!(accepting.phase(), KeyPhase::Accepting);
    let (old, new) = (held(OLD, &[]), held(NEW, &[]));
    let sealed = accepting.sealer.seal("value", "here");
    assert_eq!(old.sealer.open(&sealed, "here").unwrap(), "value");
    assert!(new.sealer.open(&sealed, "here").is_err());
    assert_eq!(accepting.sealer.open(&new.sealer.seal("next", "here"), "here").unwrap(), "next");
}

#[test]
fn switched_seals_under_the_new_key_and_opens_under_the_one_before() {
    let switched = held(NEW, &[(BEFORE, OLD)]);
    assert_eq!(switched.phase(), KeyPhase::Switched);
    let (old, new) = (held(OLD, &[]), held(NEW, &[]));
    assert_eq!(new.sealer.open(&switched.sealer.seal("value", "here"), "here").unwrap(), "value");
    assert_eq!(switched.sealer.open(&old.sealer.seal("before", "here"), "here").unwrap(), "before");
    assert_eq!(switched.sealer.leaving(), Some(old.sealer.using()));
}

#[test]
fn every_kind_of_key_is_held_under_both() {
    let switched = held(NEW, &[(BEFORE, OLD)]);
    let old = held(OLD, &[]);
    assert!(switched.server_keys.verify(b"srv_a", &old.server_keys.sign(b"srv_a")));
    assert!(switched.app_keys.verify(b"app", &old.app_keys.sign(b"app")));
    assert!(!switched.server_keys.verify(b"srv_a", &old.app_keys.sign(b"srv_a")));
    assert_eq!(switched.signer.public_keys().len(), 2);
    assert!(switched.signer.public_keys().contains(&old.signer.public_key()));
    assert_ne!(switched.signer.public_key(), old.signer.public_key());
}

/// The start check compares ids, which are the bytes': a key put back in capitals passed it, opened every variable, and
/// then refused every server and app.
#[test]
fn the_same_key_in_capitals_is_the_same_key_to_every_server_and_app() {
    const KEY: &str = "abababababababababababababababababababababababababababababababab";
    let (before, restored) = (held(KEY, &[]), held(&KEY.to_uppercase(), &[]));
    assert!(restored.server_keys.verify(b"srv_a", &before.server_keys.sign(b"srv_a")));
    assert!(restored.app_keys.verify(b"app", &before.app_keys.sign(b"app")));
    assert!(restored.domain_proofs.verify(b"team", &before.domain_proofs.sign(b"team")));
}

#[test]
fn values_under_a_lost_key_are_let_go_only_when_the_operator_says() {
    assert!(held(OLD, &[(LOST, "1")]).lost);
    assert!(!held(OLD, &[(LOST, "0")]).lost);
    assert_eq!(keys(Some(OLD), &[(LOST, "maybe")]).unwrap_err(), SecretKeyError::BadLost("maybe".to_owned()));
}

#[test]
fn a_servers_record_is_written_when_its_key_changes_and_once_a_minute_otherwise() {
    use std::time::{Duration, Instant};

    use crate::secret_keys::{RECORD_AGAIN, Recorded};

    let recorded = Recorded::default();
    let (server, old, new) = (
        weft_domain::ServerId::parse("srv_1").unwrap(),
        KeyId::parse("old").unwrap(),
        KeyId::parse("new").unwrap(),
    );
    let now = Instant::now();
    assert!(recorded.due(&server, &old, now), "nothing written yet");
    recorded.wrote(&server, &old, now);
    assert!(!recorded.due(&server, &old, now + Duration::from_secs(1)), "written a second ago");
    assert!(recorded.due(&server, &new, now + Duration::from_secs(1)), "another key");
    assert!(recorded.due(&server, &old, now + RECORD_AGAIN), "another control plane may have written since");
}

#[test]
fn forgets_the_servers_that_have_not_called_for_a_minute() {
    use std::time::Instant;

    use crate::secret_keys::{RECORD_AGAIN, Recorded};

    let recorded = Recorded::default();
    let key = KeyId::parse("key").unwrap();
    let server = |n: u32| weft_domain::ServerId::parse(&format!("srv_{n}")).unwrap();
    let now = Instant::now();
    (0..50).for_each(|n| recorded.wrote(&server(n), &key, now));
    recorded.wrote(&server(50), &key, now + RECORD_AGAIN);
    assert_eq!(recorded.0.lock().unwrap().len(), 1, "every other is written again when it next calls in");
}
