use weft_adapter_fakes::{TestMessageAuth, TestSealer, TestSignatureCheck, TestSigner};
use weft_ports::SignatureCheck;

use super::*;

fn id(text: &str) -> KeyId {
    KeyId::parse(text).unwrap()
}

fn sealer(key: &str) -> Keyed<dyn Sealer> {
    Keyed::new(id(key), Arc::new(TestSealer::under(key)))
}

fn auth(key: &str) -> Keyed<dyn MessageAuth> {
    Keyed::new(id(key), Arc::new(TestMessageAuth::new(key)))
}

weft_testkit::sealer_contract!(KeyRing::switched(sealer("new"), sealer("old")));

#[test]
fn opens_under_either_key_and_seals_under_the_one_it_uses() {
    let (old, new) = (TestSealer::under("old"), TestSealer::under("new"));
    let ring = KeyRing::switched(sealer("new"), sealer("old"));
    let before = old.seal("secret", "prj_1/KEY");
    assert_eq!(ring.open_keyed(&before, "prj_1/KEY").unwrap(), ("secret".to_owned(), &id("old")));
    let after = ring.seal("secret", "prj_1/KEY");
    assert_eq!(new.open(&after, "prj_1/KEY").unwrap(), "secret");
    assert_eq!(old.open(&after, "prj_1/KEY"), Err(OpenError), "sealed under the new key alone");

    let accepting = KeyRing::accepting(sealer("old"), sealer("new"));
    assert_eq!(old.open(&accepting.seal("secret", "prj_1/KEY"), "prj_1/KEY").unwrap(), "secret");
    assert_eq!(accepting.open(&after, "prj_1/KEY").unwrap(), "secret", "it accepts the next key already");
}

#[test]
fn an_unrelated_key_opens_nothing_a_ring_sealed_and_a_ring_opens_nothing_it_sealed() {
    let ring = KeyRing::switched(sealer("new"), sealer("old"));
    let stranger = TestSealer::under("stranger");
    assert_eq!(stranger.open(&ring.seal("secret", "prj_1/KEY"), "prj_1/KEY"), Err(OpenError));
    assert_eq!(ring.open(&stranger.seal("secret", "prj_1/KEY"), "prj_1/KEY"), Err(OpenError));
    assert_eq!(ring.reseal(&stranger.seal("secret", "prj_1/KEY"), "prj_1/KEY"), Err(OpenError));
}

#[test]
fn seals_again_only_what_is_under_the_key_before_and_only_once_switched() {
    let old = TestSealer::under("old");
    let before = old.seal("secret", "prj_1/KEY");
    let switched = KeyRing::switched(sealer("new"), sealer("old"));
    let again = switched.reseal(&before, "prj_1/KEY").unwrap().unwrap();
    assert_eq!(switched.open_keyed(&again, "prj_1/KEY").unwrap(), ("secret".to_owned(), &id("new")));
    assert_eq!(switched.reseal(&again, "prj_1/KEY"), Ok(None), "already under the new key");
    assert_eq!(switched.reseal(&before, "prj_1/OTHER"), Err(OpenError), "sealed for something else");

    let accepting = KeyRing::accepting(sealer("old"), sealer("new"));
    assert_eq!(
        accepting.reseal(&again, "prj_1/KEY"),
        Ok(None),
        "never moved back under the key that is going"
    );
    assert_eq!(accepting.reseal(&before, "prj_1/KEY"), Ok(None));
    assert_eq!(KeyRing::settled(sealer("old")).reseal(&before, "prj_1/KEY"), Ok(None));
}

#[test]
fn says_which_key_is_used_and_which_is_going() {
    let settled = KeyRing::settled(sealer("one"));
    assert_eq!((settled.phase(), settled.using(), settled.leaving()), (KeyPhase::Settled, &id("one"), None));
    assert_eq!(settled.ids(), [&id("one")]);
    let accepting = KeyRing::accepting(sealer("old"), sealer("new"));
    assert_eq!((accepting.using(), accepting.leaving()), (&id("old"), Some(&id("old"))));
    assert_eq!(accepting.ids(), [&id("old"), &id("new")]);
    let switched = KeyRing::switched(sealer("new"), sealer("old"));
    assert_eq!((switched.using(), switched.leaving()), (&id("new"), Some(&id("old"))));
    assert_eq!(switched.phase().as_str(), "switched");
    assert!(format!("{switched:?}").contains("Switched"));
}

#[test]
fn checks_a_tag_under_either_key_and_says_which() {
    let ring = KeyRing::switched(auth("new"), auth("old"));
    let (old, new) = (TestMessageAuth::new("old"), TestMessageAuth::new("new"));
    assert_eq!(ring.signed_under(b"srv_1", &old.sign(b"srv_1")), Some(&id("old")));
    assert_eq!(ring.signed_under(b"srv_1", &new.sign(b"srv_1")), Some(&id("new")));
    assert_eq!(ring.sign(b"srv_1"), new.sign(b"srv_1"), "signs under the new key");
    assert!(ring.verify(b"srv_1", &old.sign(b"srv_1")));
    let stranger = TestMessageAuth::new("stranger");
    assert_eq!(ring.signed_under(b"srv_1", &stranger.sign(b"srv_1")), None);
    assert!(!ring.verify(b"srv_1", &stranger.sign(b"srv_1")));
    assert!(!ring.verify(b"srv_2", &old.sign(b"srv_1")));
}

#[test]
fn signs_under_the_key_it_uses_and_lists_every_public_key() {
    let (new, old) = (TestSigner::default(), TestSigner::default());
    let ring: KeyRing<dyn Signer> = KeyRing::switched(
        Keyed::new(id("new"), Arc::new(new.clone())),
        Keyed::new(id("old"), Arc::new(old.clone())),
    );
    assert_eq!(ring.public_key(), new.public_key());
    assert_eq!(ring.public_keys(), [new.public_key(), old.public_key()]);
    let grant = ring.sign(b"grant");
    assert!(TestSignatureCheck.verify(&new.public_key(), b"grant", &grant));
    assert!(!TestSignatureCheck.verify(&old.public_key(), b"grant", &grant));
}
