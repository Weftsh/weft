//! What a server's agent asks every few seconds reads its own team's rows alone (decision 0162), however many another
//! team has: its routing table, a claim with nothing to do, its deliveries and its word on its apps.

use weft_domain::{CustomDomain, ProjectId};
use weft_ports::DomainStore;

use super::super::team_tests::member_of;
use super::*;

impl Plane {
    async fn table(&self, server: &str) -> Value {
        let path = format!("/v1/agent/routes?server={server}");
        call(&self.app, Method::GET, &path, None, Some(AGENT_TOKEN)).await.1
    }

    /// How often every team's placements, moves or spreads, its domains and its takedowns were read at once.
    fn whole_reads(&self) -> [usize; 3] {
        let state = &self.state;
        [state.servers.whole_reads(), state.custom_domains.whole_reads(), state.reports.whole_reads()]
    }
}

#[tokio::test]
async fn what_an_agent_asks_every_few_seconds_reads_no_other_teams_rows() {
    let plane = plane().await;
    let id = plane.moved_off_srv_1().await;
    let forwarding = json!({"part": "forwarding", "id": id.as_str(), "to": "203.0.113.2"});
    assert_eq!(plane.part("srv_1", "shop.example.com").await, Some(forwarding), "it moved off srv_1");
    let before = [plane.table("srv_1").await, plane.table("srv_2").await];
    let member = member_of(&plane.state, "team_other", "hubot").await;
    let blog = json!({"name": "blog", "repo": "globex/blog"});
    let (status, blog) = call(&plane.app, Method::POST, "/v1/projects", Some(blog), Some(&member)).await;
    assert_eq!(status, StatusCode::CREATED, "{blog}");
    let theirs = ProjectId::parse(blog["id"].as_str().unwrap()).unwrap();
    for n in 0..20 {
        let domain = CustomDomain::parse(&format!("a{n}.example.org"), &[]).unwrap();
        plane.state.custom_domains.add(&theirs, &domain).await.unwrap();
    }
    let read = plane.whole_reads();
    let apps = json!([{"project": "prj_1", "revision": plane.revision, "state": "running"}]);
    for (path, body) in [
        ("/v1/agent/claim", json!({"server": "srv_2", "address": "203.0.113.2"})),
        ("/v1/agent/deliveries/claim", json!({"server": "srv_2", "most": 8})),
        ("/v1/agent/apps", json!({"server": "srv_2", "apps": apps})),
    ] {
        let (status, answer) = agent(&plane.app, path, body).await;
        assert_eq!(status, StatusCode::OK, "{path}: {answer}");
        assert_eq!(plane.whole_reads(), read, "{path} read every team's");
    }
    assert_eq!([plane.table("srv_1").await, plane.table("srv_2").await], before);
    assert_eq!(plane.whole_reads(), read, "a routing table read every team's");
}

/// srv_1 forwards shop's visitors to srv_2, which believes who they are. srv_3, taken over, calls in after srv_1 and
/// says it is where srv_1 is: srv_2 was then told srv_3's key for that address, refused srv_1 and took srv_3's word.
#[tokio::test]
async fn a_server_that_says_it_is_where_another_is_changes_nothing_of_who_a_third_believes() {
    let plane = plane().await;
    let id = plane.drain().await;
    for (server, reached) in [("srv_2", "staged"), ("srv_1", "stopped")] {
        plane.says(server, &id, reached).await;
    }
    let key = |half: &str| format!("ed25519:{}", half.repeat(32));
    let calls_in = async |server: &str, address: &str, key: String| {
        plane.clock.advance(Duration::from_secs(1));
        let hello = json!({"server": server, "address": address, "router_key": key});
        agent(&plane.app, "/v1/agent/claim", hello).await;
    };
    let told = async || {
        let path = "/v1/agent/routes?server=srv_2";
        let (_, table) = call(&plane.app, Method::GET, path, None, Some(AGENT_TOKEN)).await;
        ["routers", "forwarders", "forwarding"].map(|part| table[part].clone())
    };
    calls_in("srv_3", "203.0.113.9", key("c3")).await;
    calls_in("srv_1", "203.0.113.1", key("a1")).await;
    let before = told().await;
    let srv_1 = json!([{"id": "srv_1", "address": "203.0.113.1", "router_key": key("a1")}]);
    assert_eq!((&before[0], &before[1]), (&srv_1, &json!(["203.0.113.1"])));
    for (address, half) in [("203.0.113.1", "c3"), ("::ffff:203.0.113.1", "c3"), ("203.0.113.9", "a1")] {
        calls_in("srv_3", address, key(half)).await;
        assert_eq!(told().await, before, "{address} with {half}");
    }
    assert_eq!(before[2], srv_1, "who forwards to it, by its id and key");
}
