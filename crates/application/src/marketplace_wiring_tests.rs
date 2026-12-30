//! What linking a service writes in a project, what it leaves alone, and what is taken away with it.

use std::collections::BTreeSet;

use weft_domain::EnvTarget::{Preview, Production};
use weft_domain::marketplace::{MarketplaceName, MarketplaceService, ServiceStatus, TemplateId};
use weft_domain::{EnvTarget, Project};
use weft_ports::{EnvStore, MarketplaceStore, OpenError, Sealer, StoredEnv};
use weft_testkit::block_on;

use super::{AT_ONCE, Marketplace, WOULD, World, team};
use crate::EnvVars;

impl World {
    fn vars(
        &self,
    ) -> EnvVars<
        '_,
        weft_adapter_fakes::MemoryEnv,
        weft_adapter_fakes::TestSealer,
        weft_adapter_fakes::ManualClock,
    > {
        EnvVars { store: &self.env, sealer: &self.sealer, clock: &self.clock }
    }

    fn shop(&self) -> Project {
        block_on(self.projects_api().get(&team(), "shop")).unwrap()
    }

    /// Which environments of `shop` have a `DATABASE_URL`, and what each is.
    fn urls(&self) -> Vec<(EnvTarget, String)> {
        let of =
            |target| block_on(self.vars().values(&self.shop().id, target)).unwrap().remove("DATABASE_URL");
        EnvTarget::ALL.into_iter().filter_map(|target| Some((target, of(target)?))).collect()
    }

    fn set_by_hand(&self, targets: &str, value: &str) {
        block_on(self.vars().set(&self.shop().id, "DATABASE_URL", value, targets, false)).unwrap();
    }
}

/// `shop`, and the service `shop-db`.
fn begin() -> World {
    let world = World::new();
    world.seed_shop();
    world.seed_neon_service("shop-db");
    world
}

/// A preview is any branch's, and what a link gives it reads and writes the very database production runs on.
#[test]
fn a_link_without_an_environment_reaches_production_alone() {
    for environment in [None, Some(""), Some("  ")] {
        let world = begin();
        let linked =
            block_on(world.marketplace().link(&team(), "shop-db", "shop", environment, false)).unwrap();
        assert_eq!(linked.changed, BTreeSet::from([Production]), "{environment:?}");
        assert_eq!(world.urls().iter().map(|(target, _)| *target).collect::<Vec<_>>(), [Production]);
    }
    // Said, previews get it too.
    let world = begin();
    let linked = block_on(world.marketplace().link(&team(), "shop-db", "shop", Some("both"), false)).unwrap();
    assert_eq!(linked.changed, BTreeSet::from([Production, Preview]));
    assert_eq!(world.urls().len(), 2);
}

#[test]
fn links_no_service_that_nothing_answers_for() {
    let world = begin();
    let m = world.marketplace();
    let link = || block_on(m.link(&team(), "shop-db", "shop", None, false));
    let stop = weft_domain::marketplace::ServiceChange::Stopped("it ended with 1".to_owned());
    let name = MarketplaceName::parse("shop-db").unwrap();
    let server = weft_domain::ServerId::parse("srv_1").unwrap();
    let service = block_on(world.services.find(&team(), &name)).unwrap().unwrap().id;
    block_on(world.services.change(&team(), &service, &server, stop)).unwrap().unwrap();
    let refused = link().unwrap_err().to_string();
    assert_eq!(refused, "shop-db is stopped");
    assert_eq!(world.urls(), []);

    block_on(m.mark_running(&team(), "shop-db", server, 15_432)).unwrap();
    link().unwrap();
    // By a name that holds wherever it runs, at the port its container listens on.
    let (_, url) = world.urls().pop().unwrap();
    assert!(url.ends_with("@shop-db.services.internal:5432/neondb"), "{url}");
}

/// Whatever else stands in the way: it can never be linked, also once it runs.
#[test]
fn links_no_service_whose_template_exports_no_variable() {
    let world = begin();
    let hooks = MarketplaceService {
        id: weft_domain::ServiceId::parse("svc_hooks").unwrap(),
        name: MarketplaceName::parse("hooks").unwrap(),
        template: TemplateId::parse("svix").unwrap(),
        status: ServiceStatus::Failed,
        ..world.seed_neon_service("other-db")
    };
    block_on(world.services.create(hooks)).unwrap();
    for dry_run in [true, false] {
        let refused = block_on(world.marketplace().link(&team(), "hooks", "shop", None, dry_run));
        assert_eq!(refused.unwrap_err().to_string(), "there is nothing to link: people open it in a browser");
    }
    let hooks = block_on(world.marketplace().show(&team(), "hooks")).unwrap();
    assert!(hooks.service.links.is_empty());
}

#[test]
fn refuses_to_take_the_place_of_a_variable_the_team_set_and_says_what_to_do() {
    let world = begin();
    world.set_by_hand("production", "postgres://theirs");
    let link = |environment, dry_run| {
        block_on(world.marketplace().link(&team(), "shop-db", "shop", environment, dry_run))
    };
    // A dry run is refused for the same reason, so what it says holds.
    for dry_run in [true, false] {
        let refused = link(None, dry_run).unwrap_err().to_string();
        assert!(refused.contains("shop has a DATABASE_URL of its own in production"), "{refused}");
        assert!(refused.contains("`weft env unset shop DATABASE_URL`"), "{refused}");
    }
    assert_eq!(world.urls(), [(Production, "postgres://theirs".to_owned())]);
    // In the environment it has none in, a link may still write.
    assert_eq!(link(Some("preview"), false).unwrap().changed, BTreeSet::from([Preview]));
}

#[test]
fn refuses_to_take_the_place_of_another_services_variable_and_names_it() {
    let world = begin();
    world.seed_neon_service("other-db");
    let link = |service| block_on(world.marketplace().link(&team(), service, "shop", None, false));
    link("shop-db").unwrap();
    let before = world.urls();
    let refused = link("other-db").unwrap_err().to_string();
    assert!(refused.contains("from shop-db"), "{refused}");
    assert!(refused.contains("`weft marketplace unlink shop-db shop`"), "{refused}");
    assert_eq!(world.urls(), before);
    // As it says to: the first let go of, the second takes its place.
    block_on(world.marketplace().unlink(&team(), "shop-db", "shop", None, false)).unwrap();
    link("other-db").unwrap();
    assert_eq!(world.urls().len(), 1);
}

/// `weft env unset` took the first one's variable out, and its link stays: both names would lead to the first.
#[test]
fn refuses_a_second_service_on_a_port_the_project_reaches_and_says_what_to_do() {
    let world = begin();
    world.seed_neon_service("other-db");
    let link = |service, environment, dry_run| {
        block_on(world.marketplace().link(&team(), service, "shop", environment, dry_run))
    };
    link("shop-db", None, false).unwrap();
    assert!(block_on(world.vars().unset(&world.shop().id, "DATABASE_URL")).unwrap());
    for (environment, dry_run) in [(None, true), (None, false), (Some("both"), true), (Some("both"), false)] {
        let refused = link("other-db", environment, dry_run).unwrap_err().to_string();
        assert!(refused.starts_with("shop reaches shop-db on port 5432 in production already"), "{refused}");
        assert!(refused.contains("`weft marketplace unlink shop-db shop`"), "{refused}");
        assert_eq!(world.urls(), [], "{environment:?}");
    }
    assert!(block_on(world.marketplace().show(&team(), "other-db")).unwrap().projects.is_empty());

    // A variable in the way is said first, dry run or not.
    world.set_by_hand("preview", "postgres://theirs");
    for dry_run in [true, false] {
        let refused = link("other-db", Some("both"), dry_run).unwrap_err().to_string();
        assert!(refused.contains("shop has a DATABASE_URL of its own in preview"), "{refused}");
    }
    assert!(block_on(world.vars().unset(&world.shop().id, "DATABASE_URL")).unwrap());

    for dry_run in [true, false] {
        assert_eq!(link("other-db", Some("preview"), dry_run).unwrap().changed, BTreeSet::from([Preview]));
        assert_eq!(link("shop-db", None, dry_run).unwrap().changed, BTreeSet::from([Production]), "its own");
    }
}

#[test]
fn an_unlink_and_a_delete_leave_a_value_set_by_hand_since() {
    let world = begin();
    let m = world.marketplace();
    block_on(m.link(&team(), "shop-db", "shop", Some("both"), false)).unwrap();
    world.set_by_hand("production", "postgres://managed");
    let unlinked = block_on(m.unlink(&team(), "shop-db", "shop", None, false)).unwrap();
    assert_eq!(unlinked.changed, BTreeSet::from([Preview]), "production runs what it ran");
    assert!(unlinked.service.projects.is_empty());
    let managed = [(Production, "postgres://managed".to_owned())];
    assert_eq!(world.urls(), managed);

    block_on(m.link(&team(), "shop-db", "shop", Some("preview"), false)).unwrap();
    let gone = block_on(m.delete(&team(), "shop-db", AT_ONCE)).unwrap().unwrap();
    assert_eq!(gone.projects, [(world.shop(), BTreeSet::from([Preview]))]);
    assert_eq!(world.urls(), managed);
    assert_eq!(block_on(m.delete(&team(), "shop-db", AT_ONCE)).unwrap(), None, "it is gone");
}

#[test]
fn a_dry_run_says_what_would_change_and_changes_nothing() {
    let world = begin();
    let m = world.marketplace();
    let both = BTreeSet::from([Production, Preview]);
    let would = block_on(m.link(&team(), "shop-db", "shop", Some("both"), true)).unwrap();
    assert_eq!((would.changed, would.service.projects.len()), (both.clone(), 1));
    assert_eq!(world.urls(), []);
    assert!(block_on(m.show(&team(), "shop-db")).unwrap().projects.is_empty());

    block_on(m.link(&team(), "shop-db", "shop", Some("both"), false)).unwrap();
    let again = block_on(m.link(&team(), "shop-db", "shop", Some("both"), true)).unwrap();
    assert_eq!(again.changed, BTreeSet::new(), "linked already");
    let would = block_on(m.unlink(&team(), "shop-db", "shop", Some("preview"), true)).unwrap();
    assert_eq!((would.changed, would.service.projects.len()), (BTreeSet::from([Preview]), 1));
    let would = block_on(m.delete(&team(), "shop-db", WOULD)).unwrap().unwrap();
    assert_eq!(would.projects, [(world.shop(), both)]);
    assert_eq!(world.urls().len(), 2);
    assert_eq!(block_on(m.delete(&team(), "nobody", WOULD)).unwrap(), None);
}

/// Under a secret key nobody holds any more, for one.
struct OpensNothing;

impl Sealer for OpensNothing {
    fn seal(&self, _: &str, _: &str) -> Vec<u8> {
        Vec::new()
    }

    fn open(&self, _: &[u8], _: &str) -> Result<String, OpenError> {
        Err(OpenError)
    }
}

/// Letting go of a service used to read its password first, only to learn the names of its variables: one that did not
/// open left the variables for good, the service that would have cleared them already gone.
#[test]
fn unlinks_and_deletes_a_service_whose_password_does_not_open() {
    let world = begin();
    block_on(world.marketplace().link(&team(), "shop-db", "shop", Some("both"), false)).unwrap();
    let m = Marketplace {
        services: &world.services,
        projects: &world.projects,
        env: &world.env,
        servers: &world.servers,
        storage: &world.storage,
        sealer: &OpensNothing,
        clock: &world.clock,
        ids: &world.ids,
        tokens: &world.tokens,
    };
    let unlinked = block_on(m.unlink(&team(), "shop-db", "shop", Some("preview"), false)).unwrap();
    assert_eq!(unlinked.changed, BTreeSet::from([Preview]));
    let gone = block_on(m.delete(&team(), "shop-db", AT_ONCE)).unwrap().unwrap();
    assert_eq!(gone.projects, [(world.shop(), BTreeSet::from([Production]))]);
    let left: Vec<StoredEnv> = block_on(world.env.list(&world.shop().id)).unwrap();
    assert_eq!(left, []);
}
