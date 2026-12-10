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

#[test]
fn a_build_keeps_the_key_recorded_for_its_revision_while_it_is_held() {
    let switched = KeyRing::switched(auth("new"), auth("old"));
    assert_eq!(switched.for_build(None).id, id("new"), "a new revision is given the key used");
    assert_eq!(switched.for_build(Some(&id("old"))).id, id("old"), "built again, it keeps its app's key");
    assert_eq!(switched.for_build(Some(&id("new"))).id, id("new"));
    assert_eq!(switched.for_build(Some(&id("gone"))).id, id("new"), "a key no longer held is replaced");
    let settled = KeyRing::settled(auth("new"));
    assert_eq!(settled.for_build(Some(&id("old"))).id, id("new"));
    assert_eq!(settled.held(&id("old")).map(|keyed| &keyed.id), None);
    assert_eq!(settled.held(&id("new")).map(|keyed| &keyed.id), Some(&id("new")));
}

#[test]
fn what_is_sent_to_an_app_goes_under_the_key_it_was_given() {
    let switched = KeyRing::switched(auth("new"), auth("old"));
    assert_eq!(switched.given(Some(&id("old"))).id, id("old"));
    assert_eq!(switched.given(Some(&id("new"))).id, id("new"));
    assert_eq!(switched.given(None).id, id("old"), "built before keys were recorded, under the key before");
    assert_eq!(switched.given(Some(&id("gone"))).id, id("new"));
    let accepting = KeyRing::accepting(auth("old"), auth("new"));
    assert_eq!(accepting.given(None).id, id("old"), "before the switch, under its own key");
    assert_eq!(KeyRing::settled(auth("old")).given(None).id, id("old"));
    let signed = switched.given(None).key.sign(b"delivery");
    assert!(TestMessageAuth::new("old").verify(b"delivery", &signed), "signed under that key itself");
}
