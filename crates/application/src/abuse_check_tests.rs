use std::time::Duration;

use weft_adapter_fakes::{
    FakeReputation, ManualClock, MemoryAbuse, MemoryActivity, MemoryDeployments, MemoryProjects,
};
use weft_domain::reputation::Threat;
use weft_domain::{
    AccessPolicy, ProductionAlias, Project, ProjectSlug, RepoRef, Revision, RevisionId, RevisionStatus,
    TeamId, production_host, project_scope,
};
use weft_ports::{AbuseStore, ActivityStore, ReputationError};
use weft_testkit::block_on;

use super::*;

const OURS: OurDomains<'static> = OurDomains { platform: "weft.app", previews: "weft.page" };
const DAY: Duration = Duration::from_secs(24 * 3600);

fn production_url(project_id: &str, name: &str) -> String {
    let id = ProjectId::parse(project_id).unwrap();
    let slug = ProjectSlug::parse(name).unwrap();
    format!("https://{}/", production_host(&slug, &project_scope(&id), OURS.platform))
}

#[derive(Default)]
struct World {
    store: MemoryAbuse,
    projects: MemoryProjects,
    deployments: MemoryDeployments,
    reputation: FakeReputation,
    activity: MemoryActivity,
    clock: ManualClock,
}

impl World {
    fn check(
        &self,
    ) -> ReputationCheck<
        '_,
        MemoryAbuse,
        MemoryProjects,
        MemoryDeployments,
        FakeReputation,
        MemoryActivity,
        ManualClock,
    > {
        ReputationCheck {
            store: &self.store,
            projects: &self.projects,
            deployments: &self.deployments,
            reputation: &self.reputation,
            activity: &self.activity,
            clock: &self.clock,
            ours: OURS,
        }
    }

    /// A project made now, with something in production when `live`.
    fn project(&self, id: &str, name: &str, live: bool) -> ProjectId {
        let project = ProjectId::parse(id).unwrap();
        block_on(self.projects.create(Project {
            id: project.clone(),
            team: TeamId::parse("team_a").unwrap(),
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
            created_at: self.clock.now(),
        }))
        .unwrap();
        if live {
            let revision = RevisionId::parse(&format!("rev_{id}")).unwrap();
            block_on(self.deployments.add_revision(Revision {
                id: revision.clone(),
                project: project.clone(),
                branch: "main".to_owned(),
                environment: weft_domain::EnvTarget::Production,
                commit: None,
                commit_message: None,
                status: RevisionStatus::Ready,
                failure: None,
                warnings: Vec::new(),
                running: None,
                smoke: None,
                github: None,
                promoted_from: None,
                stops: 0,
                removed: None,
                created_at: self.clock.now(),
            }))
            .unwrap();
            let mut alias = ProductionAlias::default();
            alias.promote(&revision, RevisionStatus::Ready, 0).unwrap();
            block_on(self.deployments.save_alias(&project, &alias, 0)).unwrap();
        }
        project
    }

    fn run(&self, checked: &mut BTreeMap<ProjectId, Timestamp>) -> ReputationPass {
        block_on(self.check().run(checked)).unwrap()
    }
}

#[test]
fn takes_down_at_once_a_production_web_risk_lists_and_says_why() {
    let world = World::default();
    let shop = world.project("prj_shop", "shop", true);
    world.project("prj_blog", "blog", true);
    world.project("prj_draft", "draft", false);
    let shop_url = production_url("prj_shop", "shop");
    let blog_url = production_url("prj_blog", "blog");
    world.reputation.list(&shop_url, &[Threat::SocialEngineering]);
    let pass = world.run(&mut BTreeMap::new());
    assert_eq!(pass.asked, [blog_url.as_str(), shop_url.as_str()], "nothing live, nothing to ask");
    assert_eq!(pass.taken_down, [shop_url.as_str()]);
    let takedown = block_on(world.store.takedown_of(&shop)).unwrap().unwrap();
    assert_eq!(
        takedown.said(),
        format!(
            "taken down by this control plane's reputation check: Google's Web Risk lists {shop_url} for phishing"
        )
    );
    let logged = block_on(world.activity.recent(&TeamId::parse("team_a").unwrap(), 5)).unwrap();
    assert_eq!((logged[0].by.as_str(), logged[0].what.as_str()), (REPUTATION_CHECK, "took shop down"));
}

/// `TakedownMC.must-fail-split`: taken down first and told after, the app was down and its team never heard why.
#[test]
fn takes_down_and_tells_of_a_listed_app_at_the_next_pass_when_this_one_could_not_tell() {
    let world = World::default();
    let shop = world.project("prj_shop", "shop", true);
    world.reputation.list(&production_url("prj_shop", "shop"), &[Threat::Malware]);
    let team = TeamId::parse("team_a").unwrap();
    let mut checked = BTreeMap::new();
    world.activity.fail_next_word();
    let failed = block_on(world.check().run(&mut checked)).unwrap_err();
    assert!(matches!(failed, AbuseError::Unavailable(_)), "{failed:?}");
    assert_eq!(block_on(world.store.takedown_of(&shop)).unwrap(), None);
    assert!(block_on(world.activity.recent(&team, 5)).unwrap().is_empty());
    assert_eq!(world.run(&mut checked).taken_down.len(), 1, "asked about again at once, not a day later");
    let logged = block_on(world.activity.recent(&team, 5)).unwrap();
    assert_eq!(logged.iter().map(|e| e.what.as_str()).collect::<Vec<_>>(), ["took shop down"]);
}

#[test]
fn asks_about_a_new_app_every_half_hour_and_an_old_one_once_a_day() {
    let world = World::default();
    world.project("prj_shop", "shop", true);
    let mut checked = BTreeMap::new();
    assert_eq!(world.run(&mut checked).asked.len(), 1);
    world.clock.advance(Duration::from_secs(29 * 60));
    assert!(world.run(&mut checked).asked.is_empty());
    world.clock.advance(Duration::from_secs(60));
    assert_eq!(world.run(&mut checked).asked.len(), 1);
    world.clock.advance(7 * DAY);
    assert_eq!(world.run(&mut checked).asked.len(), 1);
    world.clock.advance(DAY - Duration::from_secs(60));
    assert!(world.run(&mut checked).asked.is_empty(), "past its first week, once a day");
    world.clock.advance(Duration::from_secs(60));
    assert_eq!(world.run(&mut checked).asked.len(), 1);
}

#[test]
fn never_takes_down_again_a_project_the_operator_put_back() {
    let world = World::default();
    let shop = world.project("prj_shop", "shop", true);
    world.reputation.list(&production_url("prj_shop", "shop"), &[Threat::Malware]);
    let mut checked = BTreeMap::new();
    assert_eq!(world.run(&mut checked).taken_down.len(), 1);
    let back = weft_testkit::tells_of_servers::word(1, "put shop back");
    assert!(block_on(world.store.restore(&world.activity, &shop, &back)).unwrap());
    world.clock.advance(DAY);
    let pass = world.run(&mut checked);
    assert_eq!((pass.asked.len(), pass.taken_down.len()), (1, 0));
    assert_eq!(block_on(world.store.takedown_of(&shop)).unwrap(), None);
}

/// Web Risk, answering about an app only once it was deleted: a pass asks it about one address after another.
struct AsDeleted<'a>(&'a World, &'a ProjectId);

impl UrlReputation for AsDeleted<'_> {
    async fn listed(&self, url: &str) -> Result<Vec<Threat>, ReputationError> {
        self.0.deployments.forget_project(self.1);
        self.0.reputation.listed(url).await
    }
}

/// What is in production is read for all at once, before the first address is asked about.
#[test]
fn never_takes_down_an_app_deleted_while_another_was_asked_about() {
    let world = World::default();
    world.project("prj_blog", "blog", true);
    let shop = world.project("prj_shop", "shop", true);
    world.reputation.list(&production_url("prj_shop", "shop"), &[Threat::Malware]);
    let reputation = AsDeleted(&world, &shop);
    let World { store, projects, deployments, activity, clock, .. } = &world;
    let check = ReputationCheck {
        store,
        projects,
        deployments,
        reputation: &reputation,
        activity,
        clock,
        ours: OURS,
    };
    let pass = block_on(check.run(&mut BTreeMap::new())).unwrap();
    assert!(pass.asked.contains(&production_url("prj_blog", "blog")), "{pass:?}");
    assert!(pass.taken_down.is_empty(), "{pass:?}");
    assert_eq!(block_on(world.store.takedown_of(&shop)).unwrap(), None);
    assert!(block_on(world.activity.recent(&TeamId::parse("team_a").unwrap(), 5)).unwrap().is_empty());
}

#[test]
fn stops_the_pass_when_web_risk_refuses_and_asks_again_next_time() {
    let world = World::default();
    world.project("prj_shop", "shop", true);
    world.reputation.refuse(true);
    let mut checked = BTreeMap::new();
    let refused = block_on(world.check().run(&mut checked)).unwrap_err();
    assert!(matches!(refused, AbuseError::Reputation(ReputationError::Refused(_))), "{refused:?}");
    assert!(checked.is_empty(), "nothing was asked about");
    world.reputation.refuse(false);
    assert_eq!(world.run(&mut checked).asked.len(), 1);
}
