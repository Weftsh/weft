use weft_adapter_fakes::{ManualClock, MemoryAppKeys};
use weft_domain::{Rotation, Timestamp};
use weft_testkit::block_on as run;

use super::*;

struct World {
    store: MemoryAppKeys,
    clock: ManualClock,
    team: TeamId,
    id: ProjectId,
    name: ProjectSlug,
}

impl World {
    fn new() -> Self {
        Self {
            store: MemoryAppKeys::default(),
            clock: ManualClock::at(1_000),
            team: TeamId::first(),
            id: ProjectId::parse("prj_shop").unwrap(),
            name: ProjectSlug::parse("shop").unwrap(),
        }
    }

    fn keys(&self) -> ProductionKeys<'_, MemoryAppKeys, ManualClock> {
        ProductionKeys { store: &self.store, clock: &self.clock }
    }

    /// How the key stands by what the store keeps, with `serves` the revision production serves.
    async fn standing(&self, serves: Option<&RevisionId>) -> KeyStanding {
        let given = match serves {
            Some(revision) => self.store.given(&self.id, revision).await.unwrap(),
            None => None,
        };
        KeyStanding::of(self.store.production(&self.id).await.unwrap(), serves, given)
    }

    fn project(&self) -> KeyedProject<'_> {
        KeyedProject { team: &self.team, id: &self.id, name: &self.name }
    }
}

fn revision(id: &str) -> RevisionId {
    RevisionId::parse(id).unwrap()
}

#[test]
fn a_build_of_production_holds_the_generation_its_revision_was_first_given() {
    run(async {
        let world = World::new();
        let keys = world.keys();
        let first = keys.for_build(world.project(), &revision("rev_1"), EnvTarget::Production).await.unwrap();
        assert_eq!(first.generation, 0);
        keys.rotate(&world.id, "octocat").await.unwrap();
        let again = keys.for_build(world.project(), &revision("rev_1"), EnvTarget::Production).await.unwrap();
        assert_eq!(again, first, "built again after the rotation: the key its first copy holds");
        let next = keys.for_build(world.project(), &revision("rev_2"), EnvTarget::Production).await.unwrap();
        assert_eq!(next.generation, 1, "the deploy the rotation made holds the new key");
        assert_eq!(keys.check(&world.id, &next).await.unwrap(), Ok(()));
        assert_eq!(
            keys.check(&world.id, &first).await.unwrap(),
            Err(AppRefused::Rotated("shop".to_owned())),
            "the old key is refused from the rotation on"
        );
    });
}

#[test]
fn a_preview_is_given_a_key_that_is_never_rotated_and_records_nothing() {
    run(async {
        let world = World::new();
        let keys = world.keys();
        keys.rotate(&world.id, "octocat").await.unwrap();
        let preview = keys.for_build(world.project(), &revision("rev_p"), EnvTarget::Preview).await.unwrap();
        assert_eq!((preview.environment, preview.generation), (EnvTarget::Preview, 0));
        assert_eq!(keys.check(&world.id, &preview).await.unwrap(), Ok(()));
        assert_eq!(world.store.given(&world.id, &revision("rev_p")).await.unwrap(), None);
    });
}

#[test]
fn delivers_productions_jobs_with_the_key_its_revision_holds() {
    run(async {
        let world = World::new();
        let keys = world.keys();
        let old = keys.for_build(world.project(), &revision("rev_1"), EnvTarget::Production).await.unwrap();
        keys.rotate(&world.id, "octocat").await.unwrap();
        let serves = revision("rev_1");
        assert_eq!(
            keys.for_delivery(world.project(), Some(&serves)).await.unwrap(),
            old,
            "until the new deploy is live, its app holds the old key, and a job queued before is still taken"
        );
        let new = keys.for_build(world.project(), &revision("rev_2"), EnvTarget::Production).await.unwrap();
        assert_eq!(keys.for_delivery(world.project(), Some(&revision("rev_2"))).await.unwrap(), new);
        let never = keys.for_delivery(world.project(), None).await.unwrap();
        assert_eq!(never.generation, 0);
    });
}

#[test]
fn says_whether_production_holds_the_key_in_use_and_who_rotated_it() {
    run(async {
        let world = World::new();
        let keys = world.keys();
        let before = world.standing(None).await;
        assert_eq!(before, KeyStanding { production: ProductionKey::default(), held: None });
        keys.for_build(world.project(), &revision("rev_1"), EnvTarget::Production).await.unwrap();
        assert_eq!(world.standing(Some(&revision("rev_1"))).await.held, Some(true));
        keys.rotate(&world.id, "octocat").await.unwrap();
        let after = world.standing(Some(&revision("rev_1"))).await;
        let rotated = Rotation { by: "octocat".to_owned(), at: Timestamp::from_millis(1_000) };
        assert_eq!(
            after,
            KeyStanding {
                production: ProductionKey { generation: 1, rotated: Some(rotated) },
                held: Some(false)
            }
        );
    });
}
