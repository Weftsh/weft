use std::time::Duration;

use weft_adapter_fakes::{ManualClock, MemoryIdempotency, TestMessageAuth, TestSealer};
use weft_domain::{Caller, GitHubLogin, TeamId, Timestamp};
use weft_testkit::block_on;

use super::*;

struct World {
    store: MemoryIdempotency,
    sealer: TestSealer,
    clock: ManualClock,
    fingerprints: TestMessageAuth,
}

/// The keys of `login` on the first team.
fn of(login: &str) -> IdempotencyScope {
    IdempotencyScope::of(&TeamId::first(), &Caller::Member(GitHubLogin::parse(login).unwrap()))
}

impl World {
    fn new() -> Self {
        Self {
            store: MemoryIdempotency::default(),
            sealer: TestSealer::default(),
            clock: ManualClock::at(1_000),
            fingerprints: TestMessageAuth::new("one key"),
        }
    }

    fn keys(&self) -> Idempotency<'_, MemoryIdempotency, TestSealer, ManualClock, TestMessageAuth> {
        Idempotency {
            store: &self.store,
            sealer: &self.sealer,
            clock: &self.clock,
            fingerprints: &self.fingerprints,
        }
    }

    fn begin(&self, login: &str, key: &str, asked: &str) -> Begun {
        block_on(self.keys().begin(&of(login), key, asked.as_bytes())).unwrap()
    }

    fn finish(&self, login: &str, key: &str, status: u16, body: &str) {
        block_on(self.keys().finish(&of(login), key, status, body, Wrote::Nothing)).unwrap();
    }

    /// What the store holds under `key`, as a copy of it would show.
    fn kept(&self, login: &str, key: &str) -> Taken {
        let now = self.clock.now();
        block_on(self.store.take(of(login).as_str(), key, "", now, Timestamp::from_millis(0))).unwrap()
    }
}

#[test]
fn runs_the_first_request_with_a_key_and_replays_its_answer_to_the_same_request() {
    let world = World::new();
    assert_eq!(world.begin("alice", "deploy-42", "POST deploy feature/x"), Begun::Run);
    world.finish("alice", "deploy-42", 202, r#"{"id":"rev_1"}"#);
    let again = world.begin("alice", "deploy-42", "POST deploy feature/x");
    assert_eq!(again, Begun::Replay { status: 202, body: r#"{"id":"rev_1"}"#.to_owned() });
}

#[test]
fn refuses_a_second_request_while_the_first_is_in_flight_and_another_request_under_the_key() {
    let world = World::new();
    assert_eq!(world.begin("alice", "k", "POST deploy feature/x"), Begun::Run);
    assert_eq!(world.begin("alice", "k", "POST deploy feature/x"), Begun::Busy);
    world.finish("alice", "k", 202, "{}");
    assert_eq!(world.begin("alice", "k", "POST deploy main"), Begun::Mismatch);
}

#[test]
fn a_request_that_changed_nothing_leaves_its_key_free() {
    let world = World::new();
    let ends = [(503, Wrote::Nothing), (402, Wrote::Nothing), (404, Wrote::Nothing), (402, Wrote::Begun)];
    for (status, wrote) in ends {
        assert_eq!(world.begin("alice", "k", "fp"), Begun::Run, "before {status}, {wrote:?}");
        block_on(world.keys().finish(&of("alice"), "k", status, "refused", wrote)).unwrap();
    }
    assert_eq!(world.begin("alice", "k", "another"), Begun::Run, "nor is it the refused request's");
    world.finish("alice", "k", 201, "{}");
    assert!(matches!(world.begin("alice", "k", "another"), Begun::Replay { status: 201, .. }));
}

#[test]
fn what_was_done_is_answered_once_whatever_its_answer_says() {
    let world = World::new();
    world.begin("alice", "k", "fp");
    block_on(world.keys().finish(&of("alice"), "k", 404, "gone since", Wrote::Done)).unwrap();
    assert!(matches!(world.begin("alice", "k", "fp"), Begun::Replay { status: 404, .. }));
}

#[test]
fn a_failure_after_the_write_began_never_gives_the_key_back() {
    let world = World::new();
    world.begin("alice", "k", "fp");
    block_on(world.keys().finish(&of("alice"), "k", 503, "not read back", Wrote::Begun)).unwrap();
    assert_eq!(
        world.begin("alice", "k", "fp"),
        Begun::Busy,
        "production may have moved: look, then a new key"
    );
    world.clock.advance(Duration::from_secs(24 * 3600 + 1));
    assert_eq!(world.begin("alice", "k", "fp"), Begun::Run, "a day later the key is new");
}

#[test]
fn keeps_an_answer_a_day_and_each_callers_keys_apart() {
    let world = World::new();
    world.begin("alice", "k", "fp");
    world.finish("alice", "k", 200, "{}");
    assert_eq!(world.begin("bob", "k", "fp"), Begun::Run, "another caller's key of the same name");
    world.clock.advance(Duration::from_secs(24 * 3600 + 1));
    assert_eq!(world.begin("alice", "k", "fp"), Begun::Run, "a day later the key is new");
}

#[test]
fn keeps_answers_sealed_and_refuses_a_key_a_header_cannot_carry() {
    let world = World::new();
    world.begin("alice", "k", "fp");
    world.finish("alice", "k", 201, r#"{"token":"wbt_secret"}"#);
    let Taken::Answered { sealed_body, .. } = world.kept("alice", "k") else {
        panic!("not answered");
    };
    assert!(
        !String::from_utf8_lossy(&sealed_body).contains("wbt_secret"),
        "a token shown once is kept sealed"
    );
    let refused = block_on(world.keys().begin(&of("alice"), "two words", b"fp"));
    assert!(matches!(refused, Err(IdempotencyError::Key(_))), "{refused:?}");
}

/// The attack: a copy of the store, without the secret key, and a guess at a short secret someone set.
#[test]
fn what_is_kept_of_a_request_cannot_be_checked_against_a_guess_without_the_key() {
    let world = World::new();
    let asked = r#"PUT /v1/projects/shop/env/PIN {"value":"4711"}"#;
    world.begin("alice", "k", asked);
    world.finish("alice", "k", 200, "{}");
    let Taken::Answered { fingerprint, .. } = world.kept("alice", "k") else { panic!("not answered") };
    assert!(!fingerprint.contains("4711"));
    let theirs = TestMessageAuth::new("another key");
    assert_ne!(base64url::encode(&theirs.sign(asked.as_bytes())), fingerprint);
    let other = World { fingerprints: theirs, ..world };
    assert_eq!(other.begin("alice", "k", asked), Begun::Mismatch, "and another key never runs it again");
}

#[test]
fn forgets_every_key_past_its_day_though_its_caller_never_comes_back() {
    let world = World::new();
    world.begin("alice", "k", "fp");
    world.finish("alice", "k", 201, r#"{"token":"wbt_secret"}"#);
    world.clock.advance(KEY_KEPT_FOR);
    assert_eq!(block_on(world.keys().forget_expired()), Ok(0), "its day is not over");
    world.clock.advance(Duration::from_millis(1));
    assert_eq!(block_on(world.keys().forget_expired()), Ok(1));
}
