//! What a promote and a rollback answer: production as the list of deployments shows it from then on, made of what was
//! read before it moved, and each refusal in its own words, the first that holds.

use std::sync::Arc;

use axum::Router;
use axum::http::{Method, StatusCode, header};
use serde_json::{Value, json};
use weft_adapter_fakes::{FakeStripe, MemoryCertificates, MemoryResolver, PLAN_PRICE};
use weft_domain::{
    BuildEnd, EnvTarget, Placement, Project, Removed, Resolved, RevisionId, RevisionStatus, ServerId, Spread,
    SpreadEvent, SpreadPhase, TeamId, failover,
};
use weft_ports::{Clock as _, DeploymentStore as _, ServerStore as _, SpreadStore as _};

use super::super::billing::tests::SECRET;
use super::super::router;
use super::super::session_tests::{cookie, send, signed_in};
use super::super::standing_in_tests::points_at;
use super::super::tests::{State, agent, authed, state};

const DEPLOYS: &str = "/v1/projects/shop/deployments";
const ROLLBACK: &str = "/v1/projects/shop/rollback";

fn promote(id: &str) -> String {
    format!("{DEPLOYS}/{id}/promote")
}

fn server(id: &str) -> ServerId {
    ServerId::parse(id).unwrap()
}

/// shop, which DNS leads to srv_1 at shop.example, beside srv_2 and srv_3.
struct Shop {
    state: State,
    app: Router,
    project: Project,
}

impl Shop {
    async fn new() -> Self {
        let resolver = MemoryResolver::default();
        let resolved = Resolved { aliases: Vec::new(), addresses: vec!["95.217.0.1".parse().unwrap()] };
        resolver.answer("shop.example", resolved);
        let checks =
            crate::domain_checks::DomainChecking::new(resolver, MemoryCertificates::default(), false);
        let state = state().with_domain_checks(checks);
        let app = router(state.clone());
        authed(&app, Method::POST, "/v1/projects", Some(json!({"name": "shop", "repo": "acme/shop"}))).await;
        let project = state.projects().get(&TeamId::first(), "shop").await.unwrap();
        let shop = Self { state, app, project };
        for n in 1..=3 {
            let hello = json!({"server": format!("srv_{n}"), "memory_mb": 4096, "spreads": true,
                "address": format!("95.217.0.{n}")});
            assert_eq!(agent(&shop.app, "/v1/agent/claim", hello).await.0, StatusCode::OK);
        }
        shop
    }

    /// The same with production on srv_1, on the second of its two deployments: which they are.
    async fn live() -> (Self, [String; 2]) {
        let shop = Self::new().await;
        let made = [shop.built("main", BuildEnd::Ready).await, shop.built("main", BuildEnd::Ready).await];
        let (environment, placed_at) = (EnvTarget::Production, shop.state.clock.now());
        let (project, server) = (shop.project.id.clone(), server("srv_1"));
        let placement = Placement { project, environment, server, memory_mb: 512, placed_at };
        assert!(shop.state.servers.place(placement).await.unwrap().is_some());
        (shop, made)
    }

    async fn built(&self, branch: &str, end: BuildEnd) -> String {
        let (_, made) = self.ask(Method::POST, DEPLOYS, Some(json!({"branch": branch}))).await;
        let id = RevisionId::parse(made["id"].as_str().unwrap()).unwrap();
        let commit = Some("c".repeat(40));
        self.state.deployments().finish(&self.project.id, &id, end, Vec::new(), commit, None).await.unwrap();
        id.to_string()
    }

    async fn ask(&self, method: Method, path: &str, body: Option<Value>) -> (StatusCode, Value) {
        authed(&self.app, method, path, body).await
    }

    /// `on` says that it runs `revision`, in place of `instead_of` where that is one.
    async fn says(&self, on: &str, revision: &str, instead_of: Option<&str>) {
        let mut app = json!({"project": self.project.id.as_str(), "revision": revision, "state": "running"});
        if let Some(other) = instead_of {
            app["stands_in_for"] = json!({"revision": other});
        }
        let (_, kept) = agent(&self.app, "/v1/agent/apps", json!({"server": on, "apps": [app]})).await;
        assert_eq!(kept["kept"], 1, "{kept}");
    }

    /// Production as the list of deployments shows it.
    async fn listed(&self) -> Value {
        let (_, list) = self.ask(Method::GET, DEPLOYS, None).await;
        let production = list.as_array().unwrap().iter().find(|d| d["production"] == true);
        production.unwrap_or_else(|| panic!("nothing in production: {list}")).clone()
    }

    /// The answer to moving production by `path` to `id`, held to say of it what the list says. The list never says that
    /// nobody has said whether its server has it (`switching`), which is given beside it.
    async fn moves(&self, path: &str, id: &str) -> (Value, Option<Value>) {
        let (status, mut answer) = self.ask(Method::POST, path, None).await;
        assert_eq!((status, &answer["id"]), (StatusCode::OK, &json!(id)), "{answer}");
        let switching = answer.as_object_mut().unwrap().remove("switching");
        assert_eq!(answer, self.listed().await, "{path}");
        (answer, switching)
    }

    /// What `path` is refused with, and that production is where it was.
    async fn refused(&self, path: &str, status: StatusCode, why: &str) {
        let before = self.state.deployments.alias(&self.project.id).await.unwrap();
        let (given, said) = self.ask(Method::POST, path, None).await;
        assert_eq!((given, said["message"].as_str()), (status, Some(why)), "{path}: {said}");
        assert_eq!(self.state.deployments.alias(&self.project.id).await.unwrap(), before, "{path}");
    }

    async fn removes(&self, branch: &str) {
        let removed = Removed { at: self.state.clock.now(), by: "ana".to_owned() };
        let marked = self.state.deployments.remove_branch(&self.project.id, branch, None, removed).await;
        assert!(!marked.unwrap().is_empty());
    }
}

#[tokio::test]
async fn answers_with_production_as_the_list_shows_it_on_its_home_server_and_at_its_own_domain() {
    let (shop, [first, second]) = Shop::live().await;
    let (rolled_back, switching) = shop.moves(ROLLBACK, &first).await;
    assert_eq!((&rolled_back["rolled_back"], switching), (&json!(true), Some(json!("srv_1"))));
    shop.says("srv_1", &second, None).await;
    let (promoted, switching) = shop.moves(&promote(&second), &second).await;
    assert_eq!((promoted.get("rolled_back"), switching), (None, None), "srv_1 says it serves this one");
    assert_eq!(promoted["app"]["state"], "running", "{promoted}");
    assert_eq!(promoted["url"], "https://shop-1757ems0.weft.test");

    let domain = json!({"domain": "shop.example"});
    let (status, added) = shop.ask(Method::POST, "/v1/projects/shop/domains", Some(domain)).await;
    assert!(status.is_success(), "{added}");
    assert_eq!(shop.moves(&promote(&first), &first).await.0["url"], "https://shop.example");
    assert_eq!(shop.moves(ROLLBACK, &second).await.0["url"], "https://shop.example");
}

#[tokio::test]
async fn answers_with_what_its_server_goes_on_serving_in_its_place() {
    let (shop, [first, second]) = Shop::live().await;
    shop.says("srv_1", &second, Some(&first)).await;
    let over = json!({"server": "srv_1", "serves": second});
    let (rolled_back, switching) = shop.moves(ROLLBACK, &first).await;
    assert_eq!((&rolled_back["moving_over"], switching), (&over, None), "{rolled_back}");
    shop.moves(&promote(&second), &second).await;
    let (promoted, switching) = shop.moves(&promote(&first), &first).await;
    assert_eq!((&promoted["moving_over"], switching), (&over, None), "{promoted}");
}

#[tokio::test]
async fn answers_with_each_of_the_three_servers_production_is_spread_over() {
    let (shop, [first, second]) = Shop::live().await;
    let (servers, made_at) = (&shop.state.servers, shop.state.clock.now());
    for on in ["srv_2", "srv_3"] {
        let (team, project, server) = (TeamId::first(), shop.project.id.clone(), server(on));
        let phase = SpreadPhase::Starting;
        let to = Spread { team, project, server, memory_mb: 512, phase, made_at, left_at: None };
        let (project, server) = (to.project.clone(), to.server.clone());
        assert!(servers.spread(to, failover::cutoff(made_at)).await.unwrap());
        assert!(servers.advance_spread(&project, &server, SpreadEvent::Serve).await.unwrap());
    }
    shop.says("srv_1", &first, None).await;
    shop.says("srv_2", &first, None).await;
    shop.says("srv_3", &second, Some(&first)).await;
    let (answer, switching) = shop.moves(ROLLBACK, &first).await;
    let on = [("srv_1", "home"), ("srv_2", "serving"), ("srv_3", "catching up")]
        .map(|(server, runs_as)| json!({"server": server, "runs_as": runs_as}));
    assert_eq!((&answer["runs_on"], switching), (&json!(on), None), "{answer}");
    assert_eq!(answer["moving_over"], json!({"server": "srv_3", "serves": second}));
    let (answer, _) = shop.moves(&promote(&second), &second).await;
    assert_eq!(answer["runs_on"][1]["runs_as"], "sending on", "{answer}");
}

/// Placed nowhere, for no server takes production, it is served by all of them: its domain is its own from this move on.
#[tokio::test]
async fn answers_at_its_own_domain_as_production_is_live_for_the_first_time() {
    let shop = Shop::new().await;
    for n in 1..=3 {
        let path = format!("/v1/servers/srv_{n}/labels");
        assert!(shop.ask(Method::PUT, &path, Some(json!({"labels": "preview"}))).await.0.is_success());
    }
    let (_, made) = shop.ask(Method::POST, DEPLOYS, None).await;
    let id = RevisionId::parse(made["id"].as_str().unwrap()).unwrap();
    let (deployments, project, ready) = (&shop.state.deployments, &shop.project.id, RevisionStatus::Ready);
    deployments.set_status(project, &id, ready, None, Vec::new(), None, None).await.unwrap();
    let domain = json!({"domain": "shop.example"});
    assert!(shop.ask(Method::POST, "/v1/projects/shop/domains", Some(domain)).await.0.is_success());
    let answer = shop.moves(&promote(id.as_str()), id.as_str()).await.0;
    assert_eq!(shop.state.servers.placements().await.unwrap(), Vec::new());
    assert_eq!(answer["url"], "https://shop.example", "{answer}");
}

/// A removal moves the alias on too, and the list shows it: with one after any of its reads, the answer says of production
/// what was read once it had moved, and reads the deployments again for nothing else.
#[tokio::test]
async fn answers_with_what_it_reads_again_only_where_production_was_moved_on_in_between() {
    for rolls_back in [false, true] {
        let (mut usual, mut in_between) = (None, 0);
        // Of a removal after the 0th nobody hears: how often a move alone reads them.
        for read in 0..=12 {
            let (shop, [first, _]) = Shop::live().await;
            let path = if rolls_back { ROLLBACK.to_owned() } else { promote(&first) };
            let (deployments, before) = (&shop.state.deployments, shop.state.deployments.times_read());
            if read > 0 {
                deployments.remove_after(read, &shop.project.id, "main");
            }
            let (status, answer) = shop.ask(Method::POST, &path, None).await;
            assert_eq!((status, &answer["id"]), (StatusCode::OK, &json!(first)), "{answer}");
            let reads = deployments.times_read() - before;
            if reads > *usual.get_or_insert(reads) {
                assert!(answer.get("removed_at").is_some(), "{path}, after read {read}: {answer}");
                in_between += 1;
            }
        }
        assert_eq!(
            in_between, 2,
            "between the alias and the deployments, and after both; rolls back: {rolls_back}"
        );
    }
}

/// What the answer alone shows, a domain here, keeps nobody from moving production, and no refusal goes by it.
#[tokio::test]
async fn moves_production_and_refuses_as_ever_where_not_all_that_is_shown_can_be_read() {
    let (shop, [first, second]) = Shop::live().await;
    let preview = shop.built("feature", BuildEnd::Ready).await;
    shop.state.custom_domains.fail(true);
    for (path, id) in [(ROLLBACK.to_owned(), &first), (promote(&second), &second)] {
        let (status, answer) = shop.ask(Method::POST, &path, None).await;
        assert_eq!(
            (status, &answer["id"], &answer["production"]),
            (StatusCode::OK, &json!(id), &json!(true))
        );
        assert_eq!(answer["switching"], "srv_1", "no server has said it serves it: {answer}");
    }
    let takedown = Some(json!({"reason": "Phishing"}));
    assert!(shop.ask(Method::POST, "/v1/abuse/takedowns/shop", takedown).await.0.is_success());
    let down =
        weft_application::takedown_refusal(&*shop.state.reports, &shop.project).await.unwrap().unwrap();
    shop.refused(&promote(&preview), StatusCode::FORBIDDEN, &down).await;
    shop.refused("/v1/projects/no-shop/rollback", StatusCode::NOT_FOUND, "no project called no-shop").await;
}

/// Placed first, so that nothing is left to fail once production has moved (`LiveIsPlaced` of `specs/tla/Promotion.tla`).
#[tokio::test]
async fn places_a_production_that_is_placed_nowhere_before_it_moves_and_says_where() {
    for (path, fails) in [(0, true), (0, false), (1, true), (1, false)] {
        let shop = Shop::new().await;
        let first = shop.built("main", BuildEnd::Ready).await;
        let second = shop.built("main", BuildEnd::Ready).await;
        let path = [promote(&first), ROLLBACK.to_owned()][path].clone();
        assert_eq!(shop.state.servers.placements().await.unwrap(), Vec::new());
        let said = if fails {
            shop.state.deployments.lose_write(1);
            let (status, said) = shop.ask(Method::POST, &path, None).await;
            assert_eq!(status, StatusCode::SERVICE_UNAVAILABLE, "{said}");
            assert_eq!(shop.listed().await["id"], second.as_str(), "it did not move");
            None
        } else {
            shop.moves(&path, &first).await.1
        };
        let placed = shop.state.servers.placements().await.unwrap();
        let [Placement { environment: EnvTarget::Production, server: home, .. }] = placed.as_slice() else {
            panic!("{placed:?}")
        };
        assert_eq!(said, (!fails).then(|| json!(home.as_str())), "its server has yet to say it serves it");
    }
}

#[tokio::test]
async fn refuses_each_in_its_own_words_and_the_first_that_holds() {
    let (shop, [first, second]) = Shop::live().await;
    let (gone, conflict) = (StatusCode::NOT_FOUND, StatusCode::CONFLICT);
    for path in ["/v1/projects/no-shop/deployments/rev_1/promote", "/v1/projects/no-shop/rollback"] {
        shop.refused(path, gone, "no project called no-shop").await;
    }
    for id in ["rev_404", "No Id"] {
        let path = promote(&id.replace(' ', "%20"));
        shop.refused(&path, gone, &format!("no deployment {id} in this project")).await;
    }
    let on = format!("production is on revision {second} already");
    shop.refused(&promote(&second), conflict, &on).await;
    let failed = shop.built("main", BuildEnd::Failed("exit 1".to_owned())).await;
    let not_ready = |id: &str| format!("revision {id} is not ready, so production cannot point at it");
    shop.refused(&promote(&failed), conflict, &not_ready(&failed)).await;

    let removed = shop.built("removed", BuildEnd::Ready).await;
    shop.removes("removed").await;
    let why = format!(
        "deployment {removed} cannot go to production: its preview was removed, and its build may be deleted at any \
         moment. To have it back, deploy the branch again, then promote that deployment"
    );
    shop.refused(&promote(&removed), conflict, &why).await;

    // Another team's project is none of theirs, whatever is asked of it.
    let theirs = TeamId::parse("team_hubot").unwrap();
    shop.state.accounts().add_member(&theirs, "hubot").await.unwrap();
    let jar = cookie(&signed_in(&shop.state, "hubot").await);
    for path in [promote(&first), ROLLBACK.to_owned()] {
        let headers = [(header::COOKIE, jar.as_str()), (header::ORIGIN, "http://cp.weft.test")];
        let sent = send(&shop.app, Method::POST, &path, &headers, None).await;
        let said: Value = serde_json::from_slice(&sent.body).unwrap();
        assert_eq!((sent.status, &said["message"]), (gone, &json!("no project called shop")), "{path}");
    }
    assert_eq!(shop.listed().await["id"], second.as_str());

    // Taken down, no preview is built, ready or not; one that is gone or unknown is said to be that.
    let ready = shop.built("feature", BuildEnd::Ready).await;
    let broken = shop.built("feature", BuildEnd::Failed("exit 1".to_owned())).await;
    let takedown = Some(json!({"reason": "Phishing"}));
    assert!(shop.ask(Method::POST, "/v1/abuse/takedowns/shop", takedown).await.0.is_success());
    let down =
        weft_application::takedown_refusal(&*shop.state.reports, &shop.project).await.unwrap().unwrap();
    assert!(down.contains("Phishing"), "{down}");
    for id in [&ready, &broken] {
        shop.refused(&promote(id), StatusCode::FORBIDDEN, &down).await;
    }
    shop.refused(&promote(&removed), conflict, &why).await;
    shop.refused(&promote(&failed), conflict, &not_ready(&failed)).await;
}

#[tokio::test]
async fn refuses_a_rollback_with_nothing_production_may_go_back_to() {
    let shop = Shop::new().await;
    let nothing = "there is no earlier revision to roll back to";
    shop.refused(ROLLBACK, StatusCode::CONFLICT, nothing).await;
    let preview = shop.built("feature", BuildEnd::Ready).await;
    points_at(&shop.state, "shop", &preview).await;
    shop.refused(ROLLBACK, StatusCode::CONFLICT, nothing).await;
    shop.built("main", BuildEnd::Ready).await;
    let only_previews = format!(
        "deployment {preview} was made as a preview, so its app holds the previews' key and variables: `weft promote \
         <project> {preview}` builds it again as production's"
    );
    shop.refused(ROLLBACK, StatusCode::CONFLICT, &only_previews).await;
}

#[tokio::test]
async fn refuses_a_preview_of_a_team_without_the_plan_and_still_moves_production() {
    let (mut shop, [first, second]) = Shop::live().await;
    let preview = shop.built("feature", BuildEnd::Ready).await;
    shop.state = shop.state.with_stripe(Arc::new(FakeStripe::default()), SECRET, PLAN_PRICE);
    shop.app = router(shop.state.clone());
    let why = weft_domain::NeedsPlan::FirstAppLive.to_string();
    shop.refused(&promote(&preview), StatusCode::PAYMENT_REQUIRED, &why).await;
    shop.moves(&promote(&first), &first).await;
    shop.moves(&promote(&second), &second).await;
    shop.moves(ROLLBACK, &first).await;
}

#[path = "promote_unread_tests.rs"]
mod promote_unread_tests;

#[path = "deploy_answer_tests.rs"]
mod deploy_answer_tests;
