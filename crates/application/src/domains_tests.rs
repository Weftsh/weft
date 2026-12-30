use std::sync::Arc;

use weft_adapter_fakes::{
    ManualClock, MemoryActivity, MemoryDomains, MemoryProjects, MemoryResolver, TestMessageAuth,
};
use weft_domain::{ProjectId, ProjectSlug, RepoRef, TeamId, Timestamp};
use weft_ports::{ActivityStore, DomainStore};
use weft_testkit::block_on;

use super::*;

/// A proof key that signs as much as the HMAC-SHA256 the control plane derives does: the test authenticator's tag is
/// shorter than a proof record takes.
struct Proofs(TestMessageAuth);

impl MessageAuth for Proofs {
    fn sign(&self, message: &[u8]) -> Vec<u8> {
        [self.0.sign(message), self.0.sign(&[message, b"again"].concat())].concat()
    }

    fn verify(&self, message: &[u8], tag: &[u8]) -> bool {
        self.sign(message) == tag
    }
}

fn project(id: &str, name: &str, team: &str) -> Project {
    Project {
        id: ProjectId::parse(id).unwrap(),
        team: TeamId::parse(team).unwrap(),
        name: ProjectSlug::parse(name).unwrap(),
        repo: RepoRef::parse("acme/shop").unwrap(),
        root: None,
        access: weft_domain::AccessPolicy::default(),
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
        created_at: Timestamp::from_millis(0),
    }
}

/// The stores and ports of one control plane.
struct World<D = MemoryDomains> {
    domains: D,
    projects: MemoryProjects,
    resolver: Arc<MemoryResolver>,
    proofs: Proofs,
    activity: MemoryActivity,
    clock: ManualClock,
}

impl World {
    fn new() -> Self {
        Self::over(MemoryDomains::default())
    }
}

impl<D: TellsOfDomains<MemoryActivity>> World<D> {
    fn over(domains: D) -> Self {
        Self {
            domains,
            projects: MemoryProjects::default(),
            resolver: Arc::default(),
            proofs: Proofs(TestMessageAuth::new("proofs")),
            activity: MemoryActivity::default(),
            clock: ManualClock::at(1_000),
        }
    }

    fn uses(
        &self,
    ) -> Domains<'_, D, MemoryProjects, Arc<MemoryResolver>, MemoryActivity, Proofs, ManualClock> {
        self.asking(Some(Arc::clone(&self.resolver)))
    }

    fn asking<'a>(
        &'a self,
        resolver: Option<Arc<MemoryResolver>>,
    ) -> Domains<'a, D, MemoryProjects, Arc<MemoryResolver>, MemoryActivity, Proofs, ManualClock> {
        Domains {
            domains: &self.domains,
            projects: &self.projects,
            platform_domains: ["weft.sh", "weft.page"],
            resolver,
            proofs: &self.proofs,
            activity: &self.activity,
            clock: &self.clock,
        }
    }

    fn has(&self, projects: &[&Project]) {
        for project in projects {
            block_on(self.projects.create((*project).clone())).unwrap();
        }
    }

    fn told(&self, team: &str) -> Vec<Activity> {
        block_on(self.activity.recent(&TeamId::parse(team).unwrap(), 10)).unwrap()
    }
}

fn record(refused: DomainsError) -> ProofRecord {
    match refused {
        DomainsError::Unproven { record, .. } | DomainsError::ProofUnread { record, .. } => *record,
        other => panic!("refused for another reason: {other}"),
    }
}

#[test]
fn names_the_project_a_domain_already_belongs_to_only_within_its_team() {
    let world = World::new();
    let (shop, blog) = (project("prj_shop", "shop", "team_acme"), project("prj_blog", "blog", "team_acme"));
    let theirs = project("prj_theirs", "theirs", "team_other");
    world.has(&[&shop, &blog, &theirs]);
    let uses = world.uses();
    block_on(uses.add(&shop, "WWW.Shop.Example")).unwrap();
    let taken = block_on(uses.add(&shop, "www.shop.example")).unwrap_err();
    assert_eq!(taken.to_string(), "www.shop.example already belongs to shop: remove it there first");
    let taken = block_on(uses.add(&blog, "www.shop.example")).unwrap_err();
    assert_eq!(taken.to_string(), "www.shop.example already belongs to shop: remove it there first");
    assert!(world.resolver.asked().is_empty(), "within a team, DNS is asked nothing");
    let refused = block_on(uses.add(&theirs, "www.shop.example")).unwrap_err().to_string();
    assert!(refused.starts_with("www.shop.example belongs to a project of another team."), "{refused}");
    assert!(!refused.contains("belongs to shop"), "another team's project is never named: {refused}");
    assert!(matches!(
        block_on(uses.add(&blog, "blog.weft.sh")),
        Err(DomainsError::Invalid(DomainError::Platform(_)))
    ));
    assert!(block_on(uses.remove(&shop, "www.shop.example")).unwrap());
    assert!(block_on(uses.list(&shop)).unwrap().is_empty());
}

#[test]
fn moves_a_domain_another_team_holds_once_dns_holds_its_proof() {
    let world = World::new();
    let (shop, theirs) =
        (project("prj_shop", "shop", "team_acme"), project("prj_theirs", "theirs", "team_other"));
    world.has(&[&shop, &theirs]);
    let uses = world.uses();
    block_on(uses.add(&shop, "www.shop.example")).unwrap();
    let refused = block_on(uses.add(&theirs, "www.shop.example")).unwrap_err();
    assert!(matches!(refused, DomainsError::Unproven { .. }));
    let said = refused.to_string();
    let record = record(refused);
    assert_eq!(
        (record.host.as_str(), record.name.as_str(), record.zone.as_str()),
        ("_weft.www.shop.example", "_weft.www", "shop.example")
    );
    assert!(
        said.contains(&format!("TXT _weft.www {} at the DNS provider for shop.example", record.value)),
        "{said}"
    );
    assert!(said.ends_with("then add it again: it moves to theirs"), "{said}");
    assert_eq!(block_on(uses.list(&shop)).unwrap().len(), 1, "a refused add moves nothing");

    world.resolver.answer_txt(&record.host, &["v=spf1 -all", &record.value]);
    world.clock.advance(std::time::Duration::from_secs(5));
    assert_eq!(block_on(uses.add(&theirs, "www.shop.example")).unwrap().to_string(), "www.shop.example");
    assert_eq!(block_on(uses.list(&theirs)).unwrap().len(), 1);
    assert!(block_on(uses.list(&shop)).unwrap().is_empty());
    let told = world.told("team_acme");
    let [entry] = told.as_slice() else { panic!("one entry: {told:?}") };
    assert_eq!(entry.what, "moved www.shop.example from shop to a project of another team");
    assert_eq!((entry.by.as_str(), entry.at, entry.done), ("weft", Timestamp::from_millis(6_000), true));
    for word in ["theirs", "team_other"] {
        assert!(!format!("{entry:?}").contains(word), "the team it left never learns who took it: {entry:?}");
    }
    assert!(world.told("team_other").is_empty());
}

/// Moved without its entry, the team it left would never learn why it stopped working: asking again finds it moved.
#[test]
fn moves_nothing_while_the_team_it_would_leave_cannot_be_told() {
    let world = World::new();
    let (shop, theirs) =
        (project("prj_shop", "shop", "team_acme"), project("prj_theirs", "theirs", "team_other"));
    world.has(&[&shop, &theirs]);
    let uses = world.uses();
    block_on(uses.add(&shop, "www.shop.example")).unwrap();
    let proof = record(block_on(uses.add(&theirs, "www.shop.example")).unwrap_err());
    world.resolver.answer_txt(&proof.host, &[&proof.value]);
    world.activity.refuse_for(&shop.team);
    let refused = block_on(uses.add(&theirs, "www.shop.example")).unwrap_err().to_string();
    assert!(refused.starts_with("domains are unavailable right now: "), "{refused}");
    assert_eq!(block_on(uses.list(&shop)).unwrap().len(), 1, "still the first team's: {refused}");
    assert!(block_on(uses.list(&theirs)).unwrap().is_empty());
    assert!(world.told("team_acme").is_empty());

    // The log takes the first team's entries again.
    world.activity.refuse_for(&TeamId::parse("team_third").unwrap());
    block_on(uses.add(&theirs, "www.shop.example")).unwrap();
    assert_eq!(block_on(uses.list(&theirs)).unwrap().len(), 1);
    assert_eq!(world.told("team_acme").len(), 1, "{:?}", world.told("team_acme"));
}

#[test]
fn shows_each_team_its_own_record_and_one_proves_nothing_for_another() {
    let world = World::new();
    let shop = project("prj_shop", "shop", "team_acme");
    let (theirs, third) =
        (project("prj_theirs", "theirs", "team_other"), project("prj_third", "third", "team_third"));
    world.has(&[&shop, &theirs, &third]);
    let uses = world.uses();
    block_on(uses.add(&shop, "shop.example")).unwrap();
    let ours = record(block_on(uses.add(&theirs, "shop.example")).unwrap_err());
    assert_eq!(
        ours,
        record(block_on(uses.add(&theirs, "shop.example")).unwrap_err()),
        "the same record each time"
    );
    assert_eq!(ours.name, "_weft", "the zone's own name has its record at _weft");
    world.resolver.answer_txt(&ours.host, &[&ours.value]);
    let refused = block_on(uses.add(&third, "shop.example")).unwrap_err();
    assert!(matches!(refused, DomainsError::Unproven { .. }), "{refused}");
    assert_ne!(record(refused).value, ours.value);
    assert_eq!(block_on(uses.list(&shop)).unwrap().len(), 1, "another team's record moves nothing");
}

#[test]
fn leaves_a_domain_where_it_is_when_dns_cannot_be_asked() {
    let world = World::new();
    let (shop, theirs) =
        (project("prj_shop", "shop", "team_acme"), project("prj_theirs", "theirs", "team_other"));
    world.has(&[&shop, &theirs]);
    block_on(world.uses().add(&shop, "www.shop.example")).unwrap();
    world.resolver.fail("_weft.www.shop.example", "the resolver timed out");
    let refused = block_on(world.uses().add(&theirs, "www.shop.example")).unwrap_err();
    assert!(matches!(refused, DomainsError::ProofUnread { .. }));
    assert!(refused.to_string().ends_with("that proves it is yours: the resolver timed out"), "{refused}");
    let refused = block_on(world.asking(None).add(&theirs, "www.shop.example")).unwrap_err().to_string();
    assert!(
        refused.ends_with("this control plane asks DNS nothing (custom domains are not checked)"),
        "{refused}"
    );
    assert_eq!(block_on(world.uses().list(&shop)).unwrap().len(), 1);
    assert!(world.told("team_acme").is_empty());
}

#[test]
fn gives_a_private_project_no_domain() {
    let world = World::new();
    let mut api = project("prj_api", "api", "team_acme");
    api.access.private = true;
    let refused = block_on(world.uses().add(&api, "api.example.com")).unwrap_err();
    assert_eq!(refused.to_string(), "api is private: it has no public address, so it can have no domain");
    assert!(block_on(world.uses().list(&api)).unwrap().is_empty(), "nothing kept");
}

/// Domains whose holder changes as each move is tried: the domain goes from one of `swap` to the other just before.
struct Contested {
    inner: MemoryDomains,
    swap: [ProjectId; 2],
}

impl DomainStore for Contested {
    async fn add(&self, project: &ProjectId, domain: &CustomDomain) -> Result<(), DomainStoreError> {
        self.inner.add(project, domain).await
    }

    async fn remove(&self, project: &ProjectId, domain: &CustomDomain) -> Result<bool, DomainStoreError> {
        self.inner.remove(project, domain).await
    }

    async fn move_to(
        &self,
        domain: &CustomDomain,
        from: &ProjectId,
        to: &ProjectId,
    ) -> Result<bool, DomainStoreError> {
        self.inner.move_to(domain, from, to).await
    }

    async fn holder(&self, domain: &CustomDomain) -> Result<Option<ProjectId>, DomainStoreError> {
        self.inner.holder(domain).await
    }

    async fn list(&self, project: &ProjectId) -> Result<Vec<CustomDomain>, DomainStoreError> {
        self.inner.list(project).await
    }

    async fn all(&self) -> Result<Vec<(CustomDomain, ProjectId)>, DomainStoreError> {
        self.inner.all().await
    }
}

impl TellsOfDomains<MemoryActivity> for Contested {
    async fn move_to_telling(
        &self,
        activity: &MemoryActivity,
        domain: &CustomDomain,
        from: &ProjectId,
        to: &ProjectId,
        word: Option<&Word>,
    ) -> Result<bool, DomainStoreError> {
        let [one, other] = &self.swap;
        let (held_by, next) =
            if self.inner.list(one).await?.contains(domain) { (one, other) } else { (other, one) };
        self.inner.move_to(domain, held_by, next).await?;
        self.inner.move_to_telling(activity, domain, from, to, word).await
    }
}

#[test]
fn reads_again_a_domain_that_changed_hands_and_gives_up_after_three_tries() {
    let third = project("prj_third", "third", "team_third");
    let (shop, theirs) =
        (project("prj_shop", "shop", "team_acme"), project("prj_theirs", "theirs", "team_other"));
    let world =
        World::over(Contested { inner: MemoryDomains::default(), swap: [shop.id.clone(), third.id.clone()] });
    world.has(&[&shop, &theirs, &third]);
    let uses = world.uses();
    block_on(uses.add(&shop, "www.shop.example")).unwrap();
    let proof = record(block_on(uses.add(&theirs, "www.shop.example")).unwrap_err());
    world.resolver.answer_txt(&proof.host, &[&proof.value]);
    let refused = block_on(uses.add(&theirs, "www.shop.example")).unwrap_err();
    assert_eq!(
        refused.to_string(),
        "domains are unavailable right now: www.shop.example changed hands 3 times while it was being moved here: add \
         it again"
    );
    assert_eq!(
        world.resolver.asked().len(),
        2,
        "DNS is asked once an add, however often the domain is read again"
    );
    assert!(block_on(uses.list(&theirs)).unwrap().is_empty());
    assert!(world.told("team_acme").is_empty() && world.told("team_third").is_empty(), "nothing moved here");
}
