use std::time::Duration;

use weft_adapter_fakes::{ManualClock, MemoryIdempotency, TestSealer};
use weft_testkit::block_on;

use super::*;

struct World {
    store: MemoryIdempotency,
    sealer: TestSealer,
    clock: ManualClock,
}

impl World {
    fn new() -> Self {
        Self {
            store: MemoryIdempotency::default(),
            sealer: TestSealer::default(),
            clock: ManualClock::at(1_000),
        }
    }

    fn keys(&self) -> Idempotency<'_, MemoryIdempotency, TestSealer, ManualClock> {
        Idempotency { store: &self.store, sealer: &self.sealer, clock: &self.clock }
    }

    fn begin(&self, scope: &str, key: &str, fingerprint: &str) -> Begun {
        block_on(self.keys().begin(scope, key, fingerprint)).unwrap()
    }
}

#[test]
fn runs_the_first_request_with_a_key_and_replays_its_answer_to_the_same_request() {
    let world = World::new();
    assert_eq!(world.begin("alice", "deploy-42", "POST deploy feature/x"), Begun::Run);
    block_on(world.keys().finish("alice", "deploy-42", 202, r#"{"id":"rev_1"}"#)).unwrap();
    let again = world.begin("alice", "deploy-42", "POST deploy feature/x");
    assert_eq!(again, Begun::Replay { status: 202, body: r#"{"id":"rev_1"}"#.to_owned() });
}

#[test]
fn refuses_a_second_request_while_the_first_is_in_flight_and_another_request_under_the_key() {
    let world = World::new();
    assert_eq!(world.begin("alice", "k", "POST deploy feature/x"), Begun::Run);
    assert_eq!(world.begin("alice", "k", "POST deploy feature/x"), Begun::Busy);
    block_on(world.keys().finish("alice", "k", 202, "{}")).unwrap();
    assert_eq!(world.begin("alice", "k", "POST deploy main"), Begun::Mismatch);
}

#[test]
fn keeps_a_refusal_but_gives_the_key_back_after_its_own_failure() {
    let world = World::new();
    world.begin("alice", "k", "fp");
    block_on(world.keys().finish("alice", "k", 503, "unavailable")).unwrap();
    assert_eq!(world.begin("alice", "k", "fp"), Begun::Run, "a 5xx changed nothing: the retry runs");
    block_on(world.keys().finish("alice", "k", 403, "forbidden")).unwrap();
    assert!(matches!(world.begin("alice", "k", "fp"), Begun::Replay { status: 403, .. }));
}

#[test]
fn keeps_an_answer_a_day_and_each_callers_keys_apart() {
    let world = World::new();
    world.begin("alice", "k", "fp");
    block_on(world.keys().finish("alice", "k", 200, "{}")).unwrap();
    assert_eq!(world.begin("agent:tok_1", "k", "fp"), Begun::Run, "another caller's key of the same name");
    world.clock.advance(Duration::from_secs(24 * 3600 + 1));
    assert_eq!(world.begin("alice", "k", "fp"), Begun::Run, "a day later the key is new");
}

#[test]
fn keeps_answers_sealed_and_refuses_a_key_a_header_cannot_carry() {
    let world = World::new();
    world.begin("alice", "k", "fp");
    block_on(world.keys().finish("alice", "k", 201, r#"{"token":"wbt_secret"}"#)).unwrap();
    let Taken::Answered { sealed_body, .. } =
        block_on(world.store.take("alice", "k", "fp", world.clock.now(), world.clock.now())).unwrap()
    else {
        panic!("not answered");
    };
    assert!(
        !String::from_utf8_lossy(&sealed_body).contains("wbt_secret"),
        "a token shown once is kept sealed"
    );
    let refused = block_on(world.keys().begin("alice", "two words", "fp"));
    assert!(matches!(refused, Err(IdempotencyError::Key(_))), "{refused:?}");
}
