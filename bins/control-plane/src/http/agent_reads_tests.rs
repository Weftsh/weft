//! What a server's agent asks every few seconds reads its own team's rows alone (decision 0162), however many another
//! team has: its routing table, a claim with nothing to do or naming a build it lacks, its deliveries and its word on
//! its apps.

use weft_domain::{CustomDomain, EnvTarget, ProjectId, RevisionId};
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

    /// docs, whose production serves a preview srv_2 built, promoted before promotes placed anything: its production is
    /// placed nowhere, so every server's table names it. Its id and that deployment's.
    async fn docs_served_everywhere(&self) -> (ProjectId, RevisionId) {
        let docs = json!({"name": "docs", "repo": "acme/docs"});
        authed(&self.app, Method::POST, "/v1/projects", Some(docs)).await;
        let feature = json!({"branch": "feature"});
        let (_, started) =
            authed(&self.app, Method::POST, "/v1/projects/docs/deployments", Some(feature)).await;
        let hello = json!({"server": "srv_2", "address": "203.0.113.2"});
        let (_, claimed) = agent(&self.app, "/v1/agent/claim", hello).await;
        let report = format!("/v1/agent/jobs/{}/report", claimed["job"]["id"].as_str().unwrap());
        let built = json!({"server": "srv_2", "succeeded": true, "commit": "d".repeat(40)});
        assert_eq!(agent(&self.app, &report, built).await.0, StatusCode::OK);
        let project = self.state.projects().get(&TeamId::first(), "docs").await.unwrap().id;
        let revision = RevisionId::parse(started["id"].as_str().unwrap()).unwrap();
        super::super::standing_in_tests::points_at(&self.state, "docs", revision.as_str()).await;
        (project, revision)
    }
}

/// What the agent's own lines in a project's logs call it.
#[tokio::test]
async fn a_servers_table_names_the_projects_it_routes_and_no_other() {
    let plane = plane().await;
    let unbuilt = json!({"name": "unbuilt", "repo": "acme/unbuilt"});
    assert_eq!(authed(&plane.app, Method::POST, "/v1/projects", Some(unbuilt)).await.0, StatusCode::CREATED);
    assert_eq!(plane.table("srv_1").await["names"], json!({"prj_1": "shop"}));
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

    let (docs, revision) = plane.docs_served_everywhere().await;
    let read = plane.whole_reads();
    let missing = json!([{"project": docs.as_str(), "revision": revision.as_str()}]);
    for (server, handed) in [("srv_1", None), ("srv_2", Some(revision.as_str()))] {
        let hello = json!({"server": server, "folder": "folder-2", "missing": missing});
        let (status, answer) = agent(&plane.app, "/v1/agent/claim", hello).await;
        assert_eq!(status, StatusCode::OK, "{answer}");
        assert_eq!(
            answer["job"]["work"]["revision"].as_str(),
            handed,
            "built again where docs runs: {answer}"
        );
        assert_eq!(plane.whole_reads(), read, "{server}'s claim naming a build it lacks read every team's");
    }
    let placed = plane.state.servers.placements_of(&[docs]).await.unwrap();
    let production = placed.iter().find(|p| p.environment == EnvTarget::Production).map(|p| &p.server);
    assert_eq!(production, Some(&server("srv_2")), "and it is placed, with its previews");
}
