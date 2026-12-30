//! The `ProjectStore` contract: `weft_testkit::project_store_contract!((store, guard))`.

use weft_domain::{
    AccessPolicy, Firewall, FirewallChange, FirewallError, FreezeAfter, FreezePolicy, Grantee, IpAction,
    IpNet, IpRule, MAX_IP_RULES, Project, ProjectId, ProjectSlug, RateLimit, RepoRef, RootDirectory, TeamId,
    Timestamp,
};
use weft_ports::{FirewallChanged, ProjectStore, ProjectStoreError};

pub use crate::project_memory::keeps_the_memory_a_projects_apps_get;
pub use crate::project_settings::makes_each_change_to_the_settings_that_stand;
use crate::project_settings::{with_access, with_build, with_freeze};
pub use crate::{project_deploy_paths::*, project_stops::*};

pub fn project(id: &str, team: &str, name: &str) -> Project {
    Project {
        id: ProjectId::parse(id).unwrap(),
        team: TeamId::parse(team).unwrap(),
        name: ProjectSlug::parse(name).unwrap(),
        repo: RepoRef::parse(&format!("acme/{name}")).unwrap(),
        root: None,
        access: AccessPolicy::default(),
        freeze: weft_domain::FreezePolicy::default(),
        memory: weft_domain::MemoryFigures::default(),
        firewall: weft_domain::Firewall::default(),
        production_branch: "main".to_owned(),
        branch_previews_enabled: true,
        auto_deploy: true,
        deploy_paths: Default::default(),
        worker_only: false,
        uptime_alerts_enabled: true,
        uptime_recovery_alerts: true,
        downtime_alert_delay_seconds: None,
        pause_alerts_during_deploy: None,
        imported_from: None,
        stopped: None,
        stops: 0,
        build: Default::default(),
        created_at: Timestamp::from_millis(1),
    }
}

fn team(id: &str) -> TeamId {
    TeamId::parse(id).unwrap()
}

fn slug(name: &str) -> ProjectSlug {
    ProjectSlug::parse(name).unwrap()
}

pub async fn finds_a_project_it_created(store: &impl ProjectStore) {
    let shop = project("prj_1", "team_a", "shop");
    store.create(shop.clone()).await.unwrap();
    assert_eq!(store.find(&team("team_a"), &slug("shop")).await.unwrap(), Some(shop));
    assert_eq!(store.find(&team("team_a"), &slug("blog")).await.unwrap(), None);
}

pub async fn refuses_a_second_project_with_the_same_name(store: &impl ProjectStore) {
    store.create(project("prj_1", "team_a", "shop")).await.unwrap();
    let again = store.create(project("prj_2", "team_a", "shop")).await;
    assert_eq!(again, Err(ProjectStoreError::NameTaken(slug("shop"))));
    let kept = store.find(&team("team_a"), &slug("shop")).await.unwrap().unwrap();
    assert_eq!(kept.id.as_str(), "prj_1");
}

pub async fn lets_another_team_reuse_a_name(store: &impl ProjectStore) {
    let shop = project("prj_1", "team_a", "shop");
    store.create(shop.clone()).await.unwrap();
    let theirs = project("prj_2", "team_b", "shop");
    store.create(theirs.clone()).await.unwrap();
    assert_eq!(store.find(&team("team_a"), &slug("shop")).await.unwrap(), Some(shop));
    assert_eq!(store.find(&team("team_b"), &slug("shop")).await.unwrap(), Some(theirs));
    assert_eq!(store.list(&team("team_b")).await.unwrap().len(), 1);
}

pub async fn finds_each_teams_project_by_scope(store: &impl ProjectStore) {
    let shop = project("prj_1", "team_a", "shop");
    store.create(shop.clone()).await.unwrap();
    let theirs = project("prj_2", "team_b", "shop");
    store.create(theirs.clone()).await.unwrap();
    let scope_a = weft_domain::project_scope(&shop.id);
    let scope_b = weft_domain::project_scope(&theirs.id);
    assert_ne!(scope_a, scope_b);
    assert_eq!(store.by_scope(&scope_a).await.unwrap(), Some(shop.clone()));
    assert_eq!(store.by_scope(&scope_b).await.unwrap(), Some(theirs));
    assert_eq!(store.by_scope("zzzzzzzz").await.unwrap(), None);
    assert_eq!(store.by_id(&shop.id).await.unwrap(), Some(shop));
    assert_eq!(store.by_id(&ProjectId::parse("prj_3").unwrap()).await.unwrap(), None);
}

pub async fn finds_every_teams_projects_of_a_repository(store: &impl ProjectStore) {
    let mut docs = project("prj_1", "team_a", "docs");
    docs.repo = RepoRef::parse("acme/site").unwrap();
    let mut site = project("prj_2", "team_b", "site");
    site.repo = RepoRef::parse("Acme/Site").unwrap();
    for project in [site.clone(), docs.clone(), project("prj_3", "team_a", "shop")] {
        store.create(project).await.unwrap();
    }
    let repo = RepoRef::parse("acme/site").unwrap();
    assert_eq!(store.with_repo(&repo).await.unwrap(), [docs, site]);
    assert!(store.with_repo(&RepoRef::parse("acme/none").unwrap()).await.unwrap().is_empty());
}

pub async fn lists_only_the_teams_projects_sorted_by_name(store: &impl ProjectStore) {
    for (id, team_id, name) in
        [("prj_1", "team_a", "web"), ("prj_2", "team_b", "api"), ("prj_3", "team_a", "blog")]
    {
        store.create(project(id, team_id, name)).await.unwrap();
    }
    let names: Vec<String> =
        store.list(&team("team_a")).await.unwrap().into_iter().map(|p| p.name.to_string()).collect();
    assert_eq!(names, ["blog", "web"]);
}

pub async fn lists_every_teams_projects_sorted_by_name(store: &impl ProjectStore) {
    for (id, team_id, name) in
        [("prj_1", "team_a", "web"), ("prj_2", "team_b", "api"), ("prj_3", "team_a", "blog")]
    {
        store.create(project(id, team_id, name)).await.unwrap();
    }
    let all: Vec<(String, String)> =
        store.all().await.unwrap().into_iter().map(|p| (p.name.to_string(), p.team.to_string())).collect();
    let all: Vec<(&str, &str)> = all.iter().map(|(n, t)| (n.as_str(), t.as_str())).collect();
    assert_eq!(all, [("api", "team_b"), ("blog", "team_a"), ("web", "team_a")]);
}

pub async fn changes_a_projects_root_directory(store: &impl ProjectStore) {
    let mut site = project("prj_1", "team_a", "site");
    site.root = RootDirectory::parse("web/site").unwrap();
    store.create(site.clone()).await.unwrap();
    assert_eq!(store.find(&team("team_a"), &slug("site")).await.unwrap(), Some(site.clone()));
    let moved = RootDirectory::parse("apps/web").unwrap();
    assert!(store.set_root(&site.id, moved.as_ref()).await.unwrap());
    let found = store.find(&team("team_a"), &slug("site")).await.unwrap().unwrap();
    assert_eq!(found.root, moved);
    assert!(store.set_root(&site.id, None).await.unwrap());
    assert_eq!(store.list(&team("team_a")).await.unwrap()[0].root, None);
    let missing = ProjectId::parse("prj_9").unwrap();
    assert!(!store.set_root(&missing, moved.as_ref()).await.unwrap());
}

pub async fn keeps_a_projects_production_branch(store: &impl ProjectStore) {
    let mut shop = project("prj_1", "team_a", "shop");
    shop.production_branch = "master".to_owned();
    store.create(shop.clone()).await.unwrap();
    assert_eq!(store.by_id(&shop.id).await.unwrap().unwrap().production_branch, "master");
    assert!(store.set_production_branch(&shop.id, "release/2026").await.unwrap());
    let found = store.find(&team("team_a"), &slug("shop")).await.unwrap().unwrap();
    assert_eq!(found.production_branch, "release/2026");
    assert_eq!(store.list(&team("team_a")).await.unwrap()[0].production_branch, "release/2026");
    let missing = ProjectId::parse("prj_9").unwrap();
    assert!(!store.set_production_branch(&missing, "main").await.unwrap());
}

pub async fn keeps_who_may_open_a_project(store: &impl ProjectStore) {
    let shop = project("prj_1", "team_a", "shop");
    store.create(shop.clone()).await.unwrap();
    let grantees = [
        Grantee::Org("acme".to_owned()),
        Grantee::Team("acme/design".to_owned()),
        Grantee::User("octocat".to_owned()),
    ];
    let policy = AccessPolicy::from_grantees(&grantees, true);
    assert!(with_access(store, &shop.id, &policy).await.unwrap());
    let found = store.find(&team("team_a"), &slug("shop")).await.unwrap().unwrap();
    assert_eq!(found.access, policy, "team members out, three in, production protected");
    assert!(!with_access(store, &ProjectId::parse("prj_9").unwrap(), &policy).await.unwrap());
    let private = AccessPolicy { private: true, ..policy };
    assert!(with_access(store, &shop.id, &private).await.unwrap());
    let found = store.find(&team("team_a"), &slug("shop")).await.unwrap().unwrap();
    assert_eq!(found.access, private, "kept private");
    assert!(store.list(&team("team_a")).await.unwrap()[0].access.private, "listed private too");
}

pub async fn keeps_whether_branch_previews_deploy(store: &impl ProjectStore) {
    let shop = project("prj_1", "team_a", "shop");
    store.create(shop.clone()).await.unwrap();
    let found = store.find(&team("team_a"), &slug("shop")).await.unwrap().unwrap();
    assert!(found.branch_previews_enabled, "new projects deploy branch previews");
    assert!(store.set_branch_previews_enabled(&shop.id, false).await.unwrap());
    assert!(!store.by_id(&shop.id).await.unwrap().unwrap().branch_previews_enabled);
    assert!(store.set_branch_previews_enabled(&shop.id, true).await.unwrap());
    assert!(store.list(&team("team_a")).await.unwrap()[0].branch_previews_enabled);
    assert!(!store.set_branch_previews_enabled(&ProjectId::parse("prj_9").unwrap(), false).await.unwrap());
}

pub async fn keeps_whether_auto_deploy_runs(store: &impl ProjectStore) {
    let shop = project("prj_1", "team_a", "shop");
    store.create(shop.clone()).await.unwrap();
    let found = store.find(&team("team_a"), &slug("shop")).await.unwrap().unwrap();
    assert!(found.auto_deploy, "new projects auto-deploy on push");
    assert!(store.set_auto_deploy(&shop.id, false).await.unwrap());
    assert!(!store.by_id(&shop.id).await.unwrap().unwrap().auto_deploy);
    assert!(store.set_auto_deploy(&shop.id, true).await.unwrap());
    assert!(store.list(&team("team_a")).await.unwrap()[0].auto_deploy);
    assert!(!store.set_auto_deploy(&ProjectId::parse("prj_9").unwrap(), false).await.unwrap());
}

pub async fn keeps_whether_a_dockerfile_project_is_worker_only(store: &impl ProjectStore) {
    let shop = project("prj_1", "team_a", "shop");
    store.create(shop.clone()).await.unwrap();
    let found = store.find(&team("team_a"), &slug("shop")).await.unwrap().unwrap();
    assert!(!found.worker_only, "new projects run a Dockerfile as web");
    assert!(store.set_worker_only(&shop.id, true).await.unwrap());
    assert!(store.by_id(&shop.id).await.unwrap().unwrap().worker_only);
    assert!(store.set_worker_only(&shop.id, false).await.unwrap());
    assert!(!store.list(&team("team_a")).await.unwrap()[0].worker_only);
    assert!(!store.set_worker_only(&ProjectId::parse("prj_9").unwrap(), true).await.unwrap());
}

pub async fn keeps_when_a_projects_apps_freeze(store: &impl ProjectStore) {
    let mut shop = project("prj_1", "team_a", "shop");
    shop.freeze.production = FreezeAfter::Minutes(45);
    store.create(shop.clone()).await.unwrap();
    let found = store.find(&team("team_a"), &slug("shop")).await.unwrap().unwrap();
    assert_eq!(found.freeze, shop.freeze, "kept as created");
    let policy = FreezePolicy { previews: FreezeAfter::Never, production: FreezeAfter::Minutes(10_080) };
    assert!(with_freeze(store, &shop.id, policy).await.unwrap());
    assert_eq!(store.by_id(&shop.id).await.unwrap().unwrap().freeze, policy);
    assert!(with_freeze(store, &shop.id, FreezePolicy::default()).await.unwrap());
    let back = store.list(&team("team_a")).await.unwrap();
    assert_eq!(back[0].freeze, FreezePolicy::default(), "back to the platform's default");
    assert_eq!(back[0].access, AccessPolicy::default(), "and nothing else changed");
    assert!(!with_freeze(store, &ProjectId::parse("prj_9").unwrap(), policy).await.unwrap());
}

pub async fn keeps_a_projects_build_settings(store: &impl ProjectStore) {
    let mut shop = project("prj_1", "team_a", "shop");
    shop.build.build_command = Some("npm run export".to_owned());
    store.create(shop.clone()).await.unwrap();
    store.create(project("prj_2", "team_a", "blog")).await.unwrap();
    let found = store.find(&team("team_a"), &slug("shop")).await.unwrap().unwrap();
    assert_eq!(found.build, shop.build, "kept as created");
    let build = weft_domain::ProjectBuild {
        install_command: Some("pnpm install --frozen-lockfile".to_owned()),
        output_directory: Some("out".to_owned()),
        dev_command: Some("pnpm dev --port $PORT".to_owned()),
        ..weft_domain::ProjectBuild::default()
    };
    assert!(with_build(store, &shop.id, &build).await.unwrap());
    let kept = store.by_id(&shop.id).await.unwrap().unwrap();
    assert_eq!(kept.build, build, "in place of what it had: its build command is gone");
    assert!(with_build(store, &shop.id, &weft_domain::ProjectBuild::default()).await.unwrap());
    let back = store.list(&team("team_a")).await.unwrap();
    assert!(back.iter().all(|p| p.build.is_empty()), "none set, and blog's never was: {back:?}");
    assert!(!with_build(store, &ProjectId::parse("prj_9").unwrap(), &build).await.unwrap());
}

pub async fn keeps_the_vercel_project_a_project_was_imported_from(store: &impl ProjectStore) {
    let shop = project("prj_1", "team_a", "shop");
    store.create(shop.clone()).await.unwrap();
    store.create(project("prj_2", "team_a", "blog")).await.unwrap();
    assert_eq!(store.by_id(&shop.id).await.unwrap().unwrap().imported_from, None, "made on Weft");
    assert!(store.set_imported_from(&shop.id, "prj_vercel1").await.unwrap());
    assert!(store.set_imported_from(&shop.id, "prj_vercel2").await.unwrap());
    let kept = store.list(&team("team_a")).await.unwrap();
    let from: Vec<_> = kept.iter().map(|p| (p.name.as_str(), p.imported_from.as_deref())).collect();
    assert_eq!(from, [("blog", None), ("shop", Some("prj_vercel2"))], "the last import's, and nobody else's");
    assert!(!store.set_imported_from(&ProjectId::parse("prj_9").unwrap(), "prj_vercel3").await.unwrap());
}

fn block(net: &str) -> FirewallChange {
    FirewallChange::Set(IpRule { net: IpNet::parse(net).unwrap(), action: IpAction::Block })
}

fn made(changed: FirewallChanged) -> (Firewall, bool) {
    match changed {
        FirewallChanged::Made { firewall, changed } => (firewall, changed),
        other => panic!("not made: {other:?}"),
    }
}

pub async fn keeps_a_projects_firewall_change_by_change(store: &impl ProjectStore) {
    let shop = project("prj_1", "team_a", "shop");
    store.create(shop.clone()).await.unwrap();
    assert!(
        store.find(&team("team_a"), &slug("shop")).await.unwrap().unwrap().firewall.is_open(),
        "open at first"
    );
    let (_, changed) = made(store.change_firewall(&shop.id, block("203.0.113.7")).await.unwrap());
    assert!(changed);
    let office = IpRule { net: IpNet::parse("2001:db8::/32").unwrap(), action: IpAction::Allow };
    made(store.change_firewall(&shop.id, FirewallChange::Set(office)).await.unwrap());
    let limit = RateLimit::new(100, 60).unwrap();
    let (firewall, _) =
        made(store.change_firewall(&shop.id, FirewallChange::Limit(Some(limit))).await.unwrap());
    assert_eq!(firewall.rules.len(), 2);
    let (firewall, changed) =
        made(store.change_firewall(&shop.id, FirewallChange::Cloudflare(true)).await.unwrap());
    assert!(changed && firewall.cloudflare, "Cloudflare in front, beside the rules (decision 0102)");
    let found = store.by_id(&shop.id).await.unwrap().unwrap();
    assert_eq!(found.firewall, firewall, "kept as it answered, rules in the order they came");
    assert_eq!(found.firewall.rules[1], office);
    assert_eq!(found.firewall.rate_limit, Some(limit));
    let (_, changed) = made(store.change_firewall(&shop.id, block("203.0.113.7")).await.unwrap());
    assert!(!changed, "already blocked");
}

pub async fn takes_a_projects_firewall_rules_away_and_changes_nobody_elses(store: &impl ProjectStore) {
    let shop = project("prj_1", "team_a", "shop");
    store.create(shop.clone()).await.unwrap();
    made(store.change_firewall(&shop.id, block("203.0.113.7")).await.unwrap());
    made(store.change_firewall(&shop.id, FirewallChange::Limit(RateLimit::new(3, 60).ok())).await.unwrap());
    let gone = FirewallChange::Remove(IpNet::parse("203.0.113.7").unwrap());
    let (firewall, changed) = made(store.change_firewall(&shop.id, gone).await.unwrap());
    assert!(changed && firewall.rules.is_empty());
    made(store.change_firewall(&shop.id, FirewallChange::Limit(None)).await.unwrap());
    let back = store.list(&team("team_a")).await.unwrap();
    assert!(back[0].firewall.is_open(), "{:?}", back[0].firewall);
    assert_eq!(back[0].access, AccessPolicy::default(), "and nothing else changed");
    let nobody = ProjectId::parse("prj_9").unwrap();
    assert_eq!(
        store.change_firewall(&nobody, block("203.0.113.7")).await.unwrap(),
        FirewallChanged::NoProject
    );
}

pub async fn makes_firewall_changes_at_once_without_losing_one_or_passing_the_limit(
    store: &impl ProjectStore,
) {
    let shop = project("prj_1", "team_a", "shop");
    store.create(shop.clone()).await.unwrap();
    let ranges: Vec<String> = (0..20).map(|n| format!("198.51.100.{n}")).collect();
    let changes = ranges.iter().map(|net| store.change_firewall(&shop.id, block(net))).collect();
    for answer in crate::all_at_once(changes).await {
        made(answer.unwrap());
    }
    let kept = store.by_id(&shop.id).await.unwrap().unwrap().firewall;
    assert_eq!(kept.rules.len(), 20, "every change at once was kept: {kept:?}");
    // Near the limit, changes at once fill it and the rest are refused, never more than it.
    let more: Vec<String> = (0..MAX_IP_RULES).map(|n| format!("10.0.{}.{}", n / 256, n % 256)).collect();
    let changes = more.iter().map(|net| store.change_firewall(&shop.id, block(net))).collect();
    let answers = crate::all_at_once(changes).await;
    let refused = answers
        .iter()
        .filter(|a| matches!(a, Ok(FirewallChanged::Refused(FirewallError::TooManyRules))))
        .count();
    assert_eq!(refused, 20, "the twenty past the limit");
    assert_eq!(store.by_id(&shop.id).await.unwrap().unwrap().firewall.rules.len(), MAX_IP_RULES);
}

#[macro_export]
macro_rules! project_store_contract {
    (async $make:expr, $run:path) => {
        mod project_store_contract {
            #[allow(unused_imports)]
            use super::*;
            $crate::__contract_cases!(project_store; async $make, $run; finds_a_project_it_created,
                refuses_a_second_project_with_the_same_name,
                lets_another_team_reuse_a_name,
                finds_each_teams_project_by_scope,
                finds_every_teams_projects_of_a_repository,
                lists_only_the_teams_projects_sorted_by_name,
                lists_every_teams_projects_sorted_by_name,
                changes_a_projects_root_directory,
                keeps_a_projects_production_branch,
                keeps_who_may_open_a_project, makes_each_change_to_the_settings_that_stand,
                keeps_whether_branch_previews_deploy,
                keeps_whether_auto_deploy_runs, keeps_a_projects_deploy_paths,
                keeps_that_a_project_is_stopped, starts_a_stopped_project_and_no_other,
                changes_no_stop_of_a_project_that_runs,
                is_started_only_by_the_deploy_noted_last, waits_for_each_server_until_it_answers_this_stop,
                keeps_whether_a_dockerfile_project_is_worker_only,
                keeps_when_a_projects_apps_freeze, keeps_the_memory_a_projects_apps_get,
                keeps_a_projects_build_settings,
                keeps_the_vercel_project_a_project_was_imported_from,
                keeps_a_projects_firewall_change_by_change,
                takes_a_projects_firewall_rules_away_and_changes_nobody_elses,
                makes_firewall_changes_at_once_without_losing_one_or_passing_the_limit);
        }
    };
    ($make:expr) => {
        mod project_store_contract {
            #[allow(unused_imports)]
            use super::*;
            $crate::__contract_cases!(project_store; sync $make; finds_a_project_it_created,
                refuses_a_second_project_with_the_same_name,
                lets_another_team_reuse_a_name,
                finds_each_teams_project_by_scope,
                finds_every_teams_projects_of_a_repository,
                lists_only_the_teams_projects_sorted_by_name,
                lists_every_teams_projects_sorted_by_name,
                changes_a_projects_root_directory,
                keeps_a_projects_production_branch,
                keeps_who_may_open_a_project, makes_each_change_to_the_settings_that_stand,
                keeps_whether_branch_previews_deploy,
                keeps_whether_auto_deploy_runs, keeps_a_projects_deploy_paths,
                keeps_that_a_project_is_stopped, starts_a_stopped_project_and_no_other,
                changes_no_stop_of_a_project_that_runs,
                is_started_only_by_the_deploy_noted_last, waits_for_each_server_until_it_answers_this_stop,
                keeps_whether_a_dockerfile_project_is_worker_only,
                keeps_when_a_projects_apps_freeze, keeps_the_memory_a_projects_apps_get,
                keeps_a_projects_build_settings,
                keeps_the_vercel_project_a_project_was_imported_from,
                keeps_a_projects_firewall_change_by_change,
                takes_a_projects_firewall_rules_away_and_changes_nobody_elses,
                makes_firewall_changes_at_once_without_losing_one_or_passing_the_limit);
        }
    };
}
