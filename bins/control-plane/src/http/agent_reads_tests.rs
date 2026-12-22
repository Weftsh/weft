//! What a server's agent asks every few seconds reads its own team's rows alone (decision 0162), however many another
//! team has: its routing table, a claim with nothing to do, its deliveries and its word on its apps.

use weft_domain::{CustomDomain, ProjectId};
use weft_ports::DomainStore;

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
    let theirs = ProjectId::parse("prj_theirs").unwrap();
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
