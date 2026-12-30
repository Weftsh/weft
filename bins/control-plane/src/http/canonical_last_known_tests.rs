//! What shows a project never waits for a look at a domain that was looked at before (decision 0098).

use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};
use std::time::Duration;

use axum::Router;
use axum::http::Method;
use serde_json::{Value, json};
use tokio::time::Instant;
use weft_adapter_fakes::{ManualClock, MemoryCertificates, MemoryResolver};
use weft_domain::{BuildEnd, Resolved, RevisionId, TeamId};
use weft_ports::DomainResolver;
use weft_testkit::time_that_ran::Limit;

use super::router;
use super::tests::{authed, state};
use crate::domain_checks::DomainChecking;

const OWN: &str = "https://www.shop.example";

/// DNS that gives no answer, ever, while it is `stuck`.
#[derive(Clone, Default)]
struct Dns {
    answers: Arc<MemoryResolver>,
    stuck: Arc<AtomicBool>,
}

impl Dns {
    fn stuck(&self, stuck: bool) {
        self.stuck.store(stuck, Ordering::SeqCst);
    }

    fn points_at_production(&self, domain: &str, host: &str) {
        self.answers.answer(domain, Resolved { aliases: vec![host.to_owned()], addresses: Vec::new() });
    }
}

impl DomainResolver for Dns {
    async fn resolve(&self, domain: &str) -> Result<Resolved, String> {
        if self.stuck.load(Ordering::SeqCst) {
            std::future::pending::<()>().await;
        }
        self.answers.resolve(domain).await
    }

    async fn txt(&self, name: &str) -> Result<Vec<String>, String> {
        self.answers.txt(name).await
    }
}

struct Plane {
    state: super::tests::State,
    app: Router,
    dns: Dns,
    clock: Arc<ManualClock>,
}

impl Plane {
    /// `shop` in production, with `www.shop.example` looked at and verified as it was added.
    async fn new() -> Self {
        let (dns, clock) = (Dns::default(), Arc::new(ManualClock::at(1_000_000)));
        dns.points_at_production("www.shop.example", "shop-1757ems0.weft.test");
        let mut state = state().with_domain_checks(checking(&dns));
        state.clock = clock.clone();
        let plane = Self { app: router(state.clone()), state, dns, clock };
        plane.ask(Method::POST, "projects", Some(json!({"name": "shop", "repo": "acme/shop"}))).await;
        let started = plane.ask(Method::POST, "projects/shop/deployments", None).await;
        let id = RevisionId::parse(started["id"].as_str().unwrap()).unwrap();
        let shop = plane.state.projects().get(&TeamId::first(), "shop").await.unwrap();
        let deployments = plane.state.deployments();
        deployments.finish(&shop.id, &id, BuildEnd::Ready, Vec::new(), None, None).await.unwrap();
        plane.ask(Method::POST, "projects/shop/domains", Some(json!({"domain": "www.shop.example"}))).await;
        plane
    }

    /// The control plane started again: nobody has looked at any domain.
    fn started_again(self) -> Self {
        let state = self.state.with_domain_checks(checking(&self.dns));
        Self { app: router(state.clone()), state, ..self }
    }

    async fn ask(&self, method: Method, path: &str, body: Option<Value>) -> Value {
        let at = format!("/v1/{path}");
        let asked = authed(&self.app, method, &at, body);
        let (status, said) = Limit::of(Duration::from_secs(60))
            .wait_for(asked)
            .await
            .unwrap_or_else(|_| panic!("{path} waits for DNS"));
        assert!(status.is_success(), "{path}: {said}");
        said
    }

    /// Where the four that show a project say production is.
    async fn shown(&self) -> [String; 4] {
        let listed = self.ask(Method::GET, "projects", None).await;
        let shop = self.ask(Method::GET, "projects/shop", None).await;
        let deployments = self.ask(Method::GET, "projects/shop/deployments", None).await;
        let uptime = self.ask(Method::GET, "projects/shop/uptime", None).await;
        [&listed[0]["url"], &shop["url"], &deployments[0]["url"], &uptime["url"]]
            .map(|url| url.as_str().unwrap().trim_end_matches('/').to_owned())
    }

    /// The looks on the side end: in memory, each is done within a few turns of the runtime.
    async fn looks_end(&self) {
        tokio::time::sleep(Duration::from_millis(1)).await;
    }
}

fn checking(dns: &Dns) -> DomainChecking {
    DomainChecking::new(dns.clone(), MemoryCertificates::default(), false)
}

#[tokio::test(start_paused = true)]
async fn what_shows_a_project_answers_with_the_last_verdict_while_dns_never_answers() {
    let plane = Plane::new().await;
    plane.dns.stuck(true);
    plane.clock.advance(Duration::from_secs(3_600));
    let before = Instant::now();
    assert_eq!(plane.shown().await, [OWN; 4]);
    assert_eq!(before.elapsed(), Duration::ZERO, "none of the four waited");
}

#[tokio::test(start_paused = true)]
async fn domains_nobody_has_looked_at_are_waited_for_half_a_second_together() {
    let plane = Plane::new().await;
    for name in ["blog", "docs"] {
        plane.ask(Method::POST, "projects", Some(json!({"name": name, "repo": "acme/blog"}))).await;
        let domain = json!({"domain": format!("{name}.example")});
        plane.ask(Method::POST, &format!("projects/{name}/domains"), Some(domain)).await;
    }
    let plane = plane.started_again();
    plane.dns.stuck(true);
    let before = Instant::now();
    let listed = plane.ask(Method::GET, "projects", None).await;
    let waited = before.elapsed();
    assert!((500..510).contains(&waited.as_millis()), "{waited:?}");
    for project in listed.as_array().unwrap() {
        assert!(project["url"].as_str().unwrap().ends_with(".weft.test"), "{project}");
    }
}

#[tokio::test(start_paused = true)]
async fn a_look_that_outlasts_the_wait_goes_on_and_is_what_the_next_answer_says() {
    /// DNS that takes three seconds.
    #[derive(Clone)]
    struct Slow(Dns);
    impl DomainResolver for Slow {
        async fn resolve(&self, domain: &str) -> Result<Resolved, String> {
            tokio::time::sleep(Duration::from_secs(3)).await;
            self.0.resolve(domain).await
        }
        async fn txt(&self, name: &str) -> Result<Vec<String>, String> {
            self.0.txt(name).await
        }
    }
    let plane = Plane::new().await;
    let slow = DomainChecking::new(Slow(plane.dns.clone()), MemoryCertificates::default(), false);
    let state = plane.state.clone().with_domain_checks(slow);
    let plane = Plane { app: router(state.clone()), state, ..plane };
    let first = plane.ask(Method::GET, "projects/shop", None).await;
    assert!(first["url"].as_str().unwrap().ends_with(".weft.test"), "{first}");
    tokio::time::sleep(Duration::from_secs(3)).await;
    assert_eq!(plane.shown().await, [OWN; 4]);
}

#[tokio::test(start_paused = true)]
async fn a_domain_no_longer_verified_is_gone_from_the_answer_after_the_look() {
    let plane = Plane::new().await;
    plane.dns.answers.forget("www.shop.example");
    plane.clock.advance(Duration::from_secs(20));
    let first = plane.ask(Method::GET, "projects", None).await;
    assert_eq!(first[0]["url"], OWN, "the last known verdict");
    plane.looks_end().await;
    for url in plane.shown().await {
        assert!(url.ends_with(".weft.test"), "{url}");
    }
}

#[tokio::test(start_paused = true)]
async fn a_deploy_and_the_uptime_loop_look_before_they_say_where_production_is() {
    let plane = Plane::new().await;
    let shop = plane.state.projects().get(&TeamId::first(), "shop").await.unwrap();
    plane.dns.answers.forget("www.shop.example");
    plane.clock.advance(Duration::from_secs(20));
    let checked = plane.state.uptime().url(&shop).await.unwrap();
    assert!(checked.ends_with(".weft.test/"), "{checked}");
    plane.dns.points_at_production("www.shop.example", "shop-1757ems0.weft.test");
    plane.clock.advance(Duration::from_secs(20));
    let started = plane.ask(Method::POST, "projects/shop/deployments", None).await;
    assert_eq!(started["url"], OWN, "{started}");
}

#[tokio::test]
async fn nothing_is_kept_of_a_domain_removed_alone_or_with_its_project() {
    let plane = Plane::new().await;
    let kept = || plane.state.domain_checks.as_ref().unwrap().kept();
    assert_eq!(kept(), 1);
    plane.ask(Method::DELETE, "projects/shop/domains/WWW.shop.example", None).await;
    assert_eq!(kept(), 0);
    plane.ask(Method::POST, "projects/shop/domains", Some(json!({"domain": "www.shop.example"}))).await;
    assert_eq!(kept(), 1);
    plane.ask(Method::DELETE, "projects/shop", None).await;
    assert_eq!(kept(), 0);
}
