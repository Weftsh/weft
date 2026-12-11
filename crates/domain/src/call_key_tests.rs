use super::*;

const AGENT: &str = "ed25519:aa";
const THIEF: &str = "ed25519:bb";

fn call() -> Call<'static> {
    Call { method: "POST", path: "/v1/agent/claim", at_ms: 7, body_sha256: "ab", authorization: "Bearer k" }
}

#[test]
fn signs_what_it_is_for_and_every_part_of_the_call() {
    assert_eq!(call().message(), b"weft agent call v1\nPOST\n/v1/agent/claim\n7\nab\nBearer k".to_vec());
    let others = [
        Call { method: "GET", ..call() },
        Call { path: "/v1/agent/claim?server=srv_b", ..call() },
        Call { at_ms: 8, ..call() },
        Call { body_sha256: "ac", ..call() },
        Call { authorization: "Bearer j", ..call() },
    ];
    for other in others {
        assert_ne!(other.message(), call().message(), "{other:?}");
    }
}

#[test]
fn writes_and_reads_a_signature_and_refuses_anything_else() {
    let signed = CallSignature { at_ms: 1_765_000_000_123, signature: vec![1, 2, 255] };
    assert_eq!(CallSignature::read(&signed.write()), Some(signed));
    for text in ["", ".", "12", "12.", ".AQI", "-1.AQI", "1x.AQI", "12.AQ I", "99999999999999999999999.AQI"] {
        assert_eq!(CallSignature::read(text), None, "{text}");
    }
}

#[test]
fn counts_a_signature_within_five_minutes_either_way() {
    let at = |at_ms| CallSignature { at_ms, signature: vec![1] };
    let now = 10 * FRESH_FOR_MS;
    assert!(at(now).fresh(now));
    assert!(at(now - FRESH_FOR_MS).fresh(now) && at(now + FRESH_FOR_MS).fresh(now));
    assert!(!at(now - FRESH_FOR_MS - 1).fresh(now), "signed too long ago");
    assert!(!at(now + FRESH_FOR_MS + 1).fresh(now), "signed by a clock too far ahead");
    assert!(!at(u64::MAX).fresh(0) && !at(0).fresh(u64::MAX));
}

#[test]
fn an_install_key_binds_the_key_it_is_first_signed_with() {
    let bound = Binding::default().admit_install(5, AGENT).unwrap();
    assert_eq!(bound.key.as_deref(), Some(AGENT));
    assert_eq!((bound.key_for, bound.stamps.used), (5, 5));
    // A lost answer, or the agent's loops calling at once: answered again.
    assert_eq!(bound.admit_install(5, AGENT), Ok(bound.clone()));
    assert_eq!(
        bound.admit_install(5, THIEF),
        Err(Refused::Taken),
        "a copy of the install, signed by another"
    );
    assert_eq!(bound.admit_install(4, THIEF), Err(Refused::Spent), "an older install");
    assert_eq!(bound.own_key(Some(THIEF)), Err(Refused::OtherKey));
    assert_eq!(bound.own_key(None), Err(Refused::Unsigned), "the kept key alone opens nothing");
}

#[test]
fn the_bound_key_is_answered_its_install_key_even_once_sealed() {
    let sealed = Binding::default().admit_install(5, AGENT).unwrap().own_key(Some(AGENT)).unwrap();
    assert_eq!(sealed.stamps, InstallStamps { used: 5, sealed: 5 });
    assert_eq!(sealed.admit_install(5, AGENT), Ok(sealed.clone()), "only its agent holds the key");
    assert_eq!(sealed.admit_install(5, THIEF), Err(Refused::Taken));
}

#[test]
fn a_newer_install_binds_afresh_and_the_old_key_stops() {
    let old = Binding::default().admit_install(5, AGENT).unwrap().own_key(Some(AGENT)).unwrap();
    let new = old.admit_install(9, "ed25519:cc").unwrap();
    assert_eq!((new.key.as_deref(), new.key_for), (Some("ed25519:cc"), 9));
    assert_eq!(new.own_key(Some(AGENT)), Err(Refused::OtherKey), "the agent installed over");
    // An install that kept its key file binds the same key again.
    assert_eq!(old.admit_install(9, AGENT).unwrap().key_for, 9);
}

#[test]
fn a_server_installed_before_call_keys_binds_at_its_first_signed_call() {
    // Its install key was traded and sealed long ago, or it never had one.
    let before = Binding { stamps: InstallStamps { used: 3, sealed: 3 }, key: None, key_for: 0 };
    assert_eq!(before.own_key(None), Ok(before.clone()), "unsigned until it signs");
    let bound = before.own_key(Some(AGENT)).unwrap();
    assert_eq!((bound.key.as_deref(), bound.key_for), (Some(AGENT), 3));
    assert_eq!(bound.own_key(Some(AGENT)), Ok(bound.clone()));
    assert_eq!(bound.own_key(None), Err(Refused::Unsigned));
    assert_eq!(bound.admit_install(3, THIEF), Err(Refused::Taken), "its old install's key, copied");
    assert_eq!(bound.admit_install(2, THIEF), Err(Refused::Spent));
    // Installed again, its new install outranks the key its own key bound.
    assert_eq!(bound.admit_install(7, "ed25519:cc").unwrap().key.as_deref(), Some("ed25519:cc"));
}

#[test]
fn an_install_key_accepted_before_call_keys_binds_once_its_agent_signs() {
    // Accepted by a control plane before this one (decision 0180), its agent not yet handed the own key.
    let accepted = Binding { stamps: InstallStamps { used: 5, sealed: 0 }, key: None, key_for: 0 };
    let bound = accepted.admit_install(5, AGENT).unwrap();
    assert_eq!((bound.key.as_deref(), bound.key_for, bound.stamps.used), (Some(AGENT), 5, 5));
}
