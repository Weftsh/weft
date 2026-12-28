use weft_adapter_fakes::{ManualClock, MemoryProjects, SequentialIds};
use weft_testkit::block_on;

use super::*;

struct World {
    store: MemoryProjects,
    ids: SequentialIds,
    clock: ManualClock,
}

impl World {
    fn new() -> Self {
        Self { store: MemoryProjects::default(), ids: SequentialIds::default(), clock: ManualClock::at(7) }
    }

    fn projects(&self) -> Projects<'_, MemoryProjects, SequentialIds, ManualClock> {
        Projects { store: &self.store, ids: &self.ids, clock: &self.clock }
    }
}

fn team() -> TeamId {
    TeamId::parse("team_a").unwrap()
}

fn new(name: &str, repo: &str) -> NewProject {
    NewProject {
        name: name.to_owned(),
        repo: repo.to_owned(),
        root_directory: None,
        production_branch: None,
        dockerfile_path: None,
        node_version: None,
    }
}

#[test]
fn creates_a_project_from_a_name_and_a_repository() {
    let world = World::new();
    let project = block_on(world.projects().create(&team(), &new("shop", "Acme/Shop"))).unwrap();
    assert_eq!(project.id.as_str(), "prj_1");
    assert_eq!(project.repo.to_string(), "acme/shop");
    assert_eq!(project.created_at.as_millis(), 7);
    assert_eq!(block_on(world.projects().get(&team(), "shop")), Ok(project));
}

#[test]
fn deploys_main_to_production_unless_the_project_names_another_branch() {
    let world = World::new();
    let shop = block_on(world.projects().create(&team(), &new("shop", "acme/shop"))).unwrap();
    assert_eq!(shop.production_branch, "main");
    let named = NewProject { production_branch: Some(" master ".to_owned()), ..new("blog", "acme/blog") };
    let blog = block_on(world.projects().create(&team(), &named)).unwrap();
    assert_eq!(blog.production_branch, "master");
    let moved = block_on(world.projects().set_production_branch(&team(), "blog", "release/2026")).unwrap();
    assert_eq!(moved.production_branch, "release/2026");
    assert_eq!(block_on(world.projects().get(&team(), "blog")).unwrap().production_branch, "release/2026");
}

#[test]
fn branch_previews_default_to_on_and_turn_off() {
    let world = World::new();
    let shop = block_on(world.projects().create(&team(), &new("shop", "acme/shop"))).unwrap();
    assert!(shop.branch_previews_enabled);
    assert!(shop.deploys_push_of("feature"));
    let off = block_on(world.projects().set_branch_previews_enabled(&team(), "shop", false)).unwrap();
    assert!(!off.branch_previews_enabled);
    assert!(!off.deploys_push_of("feature"));
    assert!(off.deploys_push_of("main"));
    assert!(!block_on(world.projects().get(&team(), "shop")).unwrap().branch_previews_enabled);
}

#[test]
fn auto_deploy_defaults_to_on_and_turn_off_skips_every_push() {
    let world = World::new();
    let shop = block_on(world.projects().create(&team(), &new("shop", "acme/shop"))).unwrap();
    assert!(shop.auto_deploy);
    assert!(shop.deploys_push_of("main"));
    let off = block_on(world.projects().set_auto_deploy(&team(), "shop", false)).unwrap();
    assert!(!off.auto_deploy);
    assert!(!off.deploys_push_of("main"));
    assert!(!off.deploys_push_of("feature"));
    assert_eq!(off.push_skip_reason("main").as_deref(), Some("auto-deploy is off"));
    let other = TeamId::parse("team_b").unwrap();
    let refused = block_on(world.projects().set_auto_deploy(&other, "shop", true));
    assert!(matches!(refused, Err(ProjectError::NotFound(_))), "another team's project: {refused:?}");
}

#[test]
fn worker_only_defaults_to_off_and_turns_on() {
    let world = World::new();
    let shop = block_on(world.projects().create(&team(), &new("shop", "acme/shop"))).unwrap();
    assert!(!shop.worker_only);
    let on = block_on(world.projects().set_worker_only(&team(), "shop", true)).unwrap();
    assert!(on.worker_only);
    assert!(block_on(world.projects().get(&team(), "shop")).unwrap().worker_only);
    let off = block_on(world.projects().set_worker_only(&team(), "shop", false)).unwrap();
    assert!(!off.worker_only);
    let other = TeamId::parse("team_b").unwrap();
    let refused = block_on(world.projects().set_worker_only(&other, "shop", true));
    assert!(matches!(refused, Err(ProjectError::NotFound(_))), "another team's project: {refused:?}");
}

#[test]
fn keeps_the_vercel_project_a_project_was_imported_from() {
    let world = World::new();
    let shop = block_on(world.projects().create(&team(), &new("shop", "acme/shop"))).unwrap();
    assert_eq!(shop.imported_from, None, "a project made on Weft was imported from nothing");
    let kept = block_on(world.projects().set_imported_from(&team(), "shop", "prj_vercel_shop")).unwrap();
    assert_eq!(kept.imported_from.as_deref(), Some("prj_vercel_shop"));
    let read = block_on(world.projects().get(&team(), "shop")).unwrap();
    assert_eq!(read.imported_from.as_deref(), Some("prj_vercel_shop"));
    let other = TeamId::parse("team_b").unwrap();
    let refused = block_on(world.projects().set_imported_from(&other, "shop", "prj_vercel_shop"));
    assert!(matches!(refused, Err(ProjectError::NotFound(_))), "another team's project: {refused:?}");
}

#[test]
fn refuses_a_production_branch_git_could_take_for_an_option() {
    let world = World::new();
    let named =
        NewProject { production_branch: Some("--upload-pack=x".to_owned()), ..new("shop", "acme/shop") };
    let refused = block_on(world.projects().create(&team(), &named));
    assert!(matches!(refused, Err(ProjectError::InvalidBranch(_))), "{refused:?}");
    block_on(world.projects().create(&team(), &new("shop", "acme/shop"))).unwrap();
    let refused = block_on(world.projects().set_production_branch(&team(), "shop", "a..b"));
    assert!(matches!(refused, Err(ProjectError::InvalidBranch(_))), "{refused:?}");
    assert_eq!(block_on(world.projects().get(&team(), "shop")).unwrap().production_branch, "main");
}

#[test]
fn refuses_a_name_the_team_already_uses() {
    let world = World::new();
    block_on(world.projects().create(&team(), &new("shop", "acme/shop"))).unwrap();
    let again = block_on(world.projects().create(&team(), &new("shop", "acme/other")));
    assert_eq!(again, Err(ProjectError::NameTaken(ProjectSlug::parse("shop").unwrap())));
}

#[test]
fn explains_a_bad_name_or_repository() {
    let world = World::new();
    let bad_name = block_on(world.projects().create(&team(), &new("My Shop", "acme/shop")));
    assert_eq!(bad_name, Err(ProjectError::InvalidName(NameError::InvalidCharacter)));
    let bad_repo = block_on(world.projects().create(&team(), &new("shop", "shop")));
    assert_eq!(bad_repo, Err(ProjectError::InvalidRepo(RepoError::Shape)));
}

#[test]
fn says_when_a_project_does_not_exist() {
    let world = World::new();
    assert_eq!(
        block_on(world.projects().get(&team(), "nope")),
        Err(ProjectError::NotFound("nope".to_owned()))
    );
    assert_eq!(
        block_on(world.projects().get(&team(), "Not A Slug")),
        Err(ProjectError::NotFound("Not A Slug".to_owned()))
    );
}

#[test]
fn keeps_where_in_the_repository_the_project_lives() {
    let world = World::new();
    let mut site = new("site", "acme/monorepo");
    site.root_directory = Some("web/site/".to_owned());
    let created = block_on(world.projects().create(&team(), &site)).unwrap();
    assert_eq!(created.root.map(|r| r.to_string()).as_deref(), Some("web/site"));
    let moved = block_on(world.projects().set_root(&team(), "site", "apps/web")).unwrap();
    assert_eq!(moved.root.map(|r| r.to_string()).as_deref(), Some("apps/web"));
    let cleared = block_on(world.projects().set_root(&team(), "site", "")).unwrap();
    assert_eq!(cleared.root, None);
    assert_eq!(block_on(world.projects().get(&team(), "site")).unwrap().root, None);
}

#[test]
fn refuses_a_root_directory_outside_the_repository() {
    let world = World::new();
    let mut site = new("site", "acme/monorepo");
    site.root_directory = Some("../elsewhere".to_owned());
    assert!(matches!(block_on(world.projects().create(&team(), &site)), Err(ProjectError::InvalidRoot(_))));
    block_on(world.projects().create(&team(), &new("site", "acme/monorepo"))).unwrap();
    let moved = block_on(world.projects().set_root(&team(), "site", "/etc"));
    assert!(matches!(moved, Err(ProjectError::InvalidRoot(_))));
    assert!(matches!(
        block_on(world.projects().set_root(&team(), "nothing", "web")),
        Err(ProjectError::NotFound(_))
    ));
}

#[test]
fn changes_when_one_environment_freezes_and_keeps_the_other() {
    use weft_domain::{FreezeAfter, FreezePolicy};
    let world = World::new();
    block_on(world.projects().create(&team(), &new("shop", "acme/shop"))).unwrap();
    let on = block_on(world.projects().set_freeze(&team(), "shop", None, Some("30"))).unwrap();
    assert_eq!(
        on.freeze,
        FreezePolicy { previews: FreezeAfter::Default, production: FreezeAfter::Minutes(30) }
    );
    let both = block_on(world.projects().set_freeze(&team(), "shop", Some("never"), None)).unwrap();
    assert_eq!(
        both.freeze,
        FreezePolicy { previews: FreezeAfter::Never, production: FreezeAfter::Minutes(30) }
    );
    assert_eq!(block_on(world.projects().get(&team(), "shop")).unwrap().freeze, both.freeze);
}

#[test]
fn refuses_a_freeze_it_cannot_read_and_changes_nothing() {
    let world = World::new();
    block_on(world.projects().create(&team(), &new("shop", "acme/shop"))).unwrap();
    let refused = block_on(world.projects().set_freeze(&team(), "shop", Some("5"), Some("soon")));
    assert!(matches!(refused, Err(ProjectError::InvalidFreeze(_))), "{refused:?}");
    let kept = block_on(world.projects().get(&team(), "shop")).unwrap();
    assert_eq!(kept.freeze, weft_domain::FreezePolicy::default(), "not even the previews' half");
    let missing = block_on(world.projects().set_freeze(&team(), "nope", Some("5"), None));
    assert_eq!(missing, Err(ProjectError::NotFound("nope".to_owned())));
}

#[test]
fn changes_the_build_settings_it_is_given_and_refuses_them_all_for_one_it_cannot_take() {
    use weft_domain::BuildSetting::{Build, Output};
    let world = World::new();
    block_on(world.projects().create(&team(), &new("site", "acme/site"))).unwrap();
    let set =
        block_on(world.projects().set_build(&team(), "site", &[(Build, "npm run export"), (Output, "out")]));
    assert_eq!(set.unwrap().build.output_directory.as_deref(), Some("out"));
    let refused = block_on(world.projects().set_build(&team(), "site", &[(Build, ""), (Output, "../up")]));
    assert!(matches!(refused, Err(ProjectError::InvalidBuild(_))), "{refused:?}");
    let kept = block_on(world.projects().get(&team(), "site")).unwrap().build;
    assert_eq!(kept.build_command.as_deref(), Some("npm run export"), "not even the build command's half");
    let cleared = block_on(world.projects().set_build(&team(), "site", &[(Build, "")])).unwrap();
    assert_eq!((cleared.build.build_command, cleared.build.output_directory.as_deref()), (None, Some("out")));
}

#[test]
fn creates_and_updates_a_projects_dockerfile_path_and_refuses_traversal() {
    use weft_domain::BuildSetting::Dockerfile;

    let world = World::new();
    let bad = NewProject { dockerfile_path: Some("../secret".to_owned()), ..new("shop", "acme/shop") };
    let refused = block_on(world.projects().create(&team(), &bad));
    assert!(matches!(refused, Err(ProjectError::InvalidBuild(_))), "{refused:?}");

    let custom =
        NewProject { dockerfile_path: Some("ci_cd/Dockerfile".to_owned()), ..new("shop", "acme/shop") };
    let created = block_on(world.projects().create(&team(), &custom)).unwrap();
    assert_eq!(created.build.dockerfile_path.as_deref(), Some("ci_cd/Dockerfile"));

    let native = block_on(world.projects().set_build(&team(), "shop", &[(Dockerfile, "none")])).unwrap();
    assert_eq!(native.build.dockerfile_path.as_deref(), Some("none"));

    let refused = block_on(world.projects().set_build(&team(), "shop", &[(Dockerfile, "/etc/Dockerfile")]));
    assert!(matches!(refused, Err(ProjectError::InvalidBuild(_))), "{refused:?}");
    assert_eq!(
        block_on(world.projects().get(&team(), "shop")).unwrap().build.dockerfile_path.as_deref(),
        Some("none")
    );

    let cleared = block_on(world.projects().set_build(&team(), "shop", &[(Dockerfile, "")])).unwrap();
    assert!(cleared.build.is_empty());
}

#[test]
fn creates_and_updates_a_projects_node_version_and_refuses_invalid() {
    use weft_domain::BuildSetting::Node;

    let world = World::new();
    let bad = NewProject { node_version: Some("not-a-version".to_owned()), ..new("shop", "acme/shop") };
    let refused = block_on(world.projects().create(&team(), &bad));
    assert!(matches!(refused, Err(ProjectError::InvalidBuild(_))), "{refused:?}");

    let pinned = NewProject { node_version: Some("20.x".to_owned()), ..new("shop", "acme/shop") };
    let created = block_on(world.projects().create(&team(), &pinned)).unwrap();
    assert_eq!(created.build.node_version.as_deref(), Some("20.x"));

    let twenty_two = block_on(world.projects().set_build(&team(), "shop", &[(Node, "22")])).unwrap();
    assert_eq!(twenty_two.build.node_version.as_deref(), Some("22"));

    let refused = block_on(world.projects().set_build(&team(), "shop", &[(Node, "15.99.x.y")]));
    assert!(matches!(refused, Err(ProjectError::InvalidBuild(_))), "{refused:?}");
    assert_eq!(
        block_on(world.projects().get(&team(), "shop")).unwrap().build.node_version.as_deref(),
        Some("22")
    );

    let cleared = block_on(world.projects().set_build(&team(), "shop", &[(Node, "auto")])).unwrap();
    assert!(cleared.build.is_empty());
}

#[test]
fn names_no_more_in_a_policy_than_it_may_and_keeps_what_one_has_over_that() {
    use weft_domain::{Grantee, MAX_GRANTEES};
    let world = World::new();
    let shop = block_on(world.projects().create(&team(), &new("shop", "acme/shop"))).unwrap();
    let user = |n: usize| Grantee::User(format!("person-{n}"));
    let allow = |who: Grantee| {
        block_on(world.projects().change_access(&team(), "shop", |p| {
            p.allow(&who);
        }))
    };
    // `team-members`, which a project starts with, is one of them.
    for n in 1..MAX_GRANTEES {
        allow(user(n)).unwrap();
    }
    assert_eq!(allow(user(MAX_GRANTEES)), Err(ProjectError::TooManyGrantees));
    allow(user(1)).expect("somebody it names already");
    // From before there was a most, a policy may name more: it keeps them, and only one more is refused.
    let over: Vec<Grantee> = (0..MAX_GRANTEES + 5).map(user).collect();
    let access = weft_domain::AccessPolicy::from_grantees(&over, false);
    assert!(block_on(weft_testkit::with_access(&world.store, &shop.id, &access)).unwrap());
    assert_eq!(allow(user(900)), Err(ProjectError::TooManyGrantees));
    let fewer = block_on(world.projects().change_access(&team(), "shop", |p| {
        p.deny(&user(3));
    }))
    .unwrap();
    assert_eq!(fewer.access.grantees().len(), MAX_GRANTEES + 4);
}
