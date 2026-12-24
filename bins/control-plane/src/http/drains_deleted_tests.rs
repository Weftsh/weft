//! A drain, and the end of one, beside the deletion of a project whose app ran on the server (decision 0193).

use weft_domain::{EnvTarget, Placement, Project, ProjectSlug, Timestamp};
use weft_ports::ProjectStore;

use super::*;

impl Plane {
    async fn asks(&self, method: Method, path: &str) -> Value {
        let (status, said) = authed(&self.app, method, path, None).await;
        assert_eq!(status, StatusCode::OK, "{path}: {said}");
        said
    }

    async fn project(&self, name: &str) -> Project {
        self.state.projects.find(&TeamId::first(), &named(name)).await.unwrap().unwrap()
    }
}

fn named(name: &str) -> ProjectSlug {
    ProjectSlug::parse(name).unwrap()
}

/// A server's claim read the project just before it was deleted, and places it just after.
#[tokio::test]
async fn a_server_is_drained_though_a_late_request_places_a_deleted_project_on_it() {
    let plane = plane().await;
    let docs = json!({"name": "docs", "repo": "acme/docs"});
    authed(&plane.app, Method::POST, "/v1/projects", Some(docs)).await;
    let docs = plane.project("docs").await.id;
    plane.asks(Method::DELETE, "/v1/projects/docs").await;
    let late = Placement {
        project: docs.clone(),
        environment: EnvTarget::Production,
        server: server("srv_1"),
        memory_mb: 512,
        placed_at: Timestamp::from_millis(1_000),
    };
    assert_eq!(plane.state.servers.place(late).await.unwrap(), None);
    let drained = plane.asks(Method::POST, "/v1/servers/srv_1/drain").await;
    assert_eq!((&drained["apps"], &drained["moving"]["app"]), (&json!(1), &json!("shop")), "{drained}");
    let moving = plane.state.servers.moving().await.unwrap();
    assert!(moving.iter().all(|m| m.project != docs), "{moving:?}");
    let undrained = plane.asks(Method::POST, "/v1/servers/srv_1/undrain").await;
    assert_eq!((&undrained["was_draining"], &undrained["moving"]["app"]), (&json!(true), &json!("shop")));
}

/// The project goes between the booking of its move and the answer.
#[tokio::test]
async fn a_drain_names_no_move_of_a_project_deleted_since_it_was_booked() {
    let plane = plane().await;
    let projects = Arc::clone(&plane.state.projects);
    plane.state.servers.before_the_next_booking(move |_| {
        projects.forget_project(&TeamId::first(), &named("shop")).unwrap();
    });
    let drained = plane.asks(Method::POST, "/v1/servers/srv_1/drain").await;
    assert_eq!(plane.state.servers.moving().await.unwrap().len(), 1, "it was booked");
    assert_eq!(drained, json!({"id": "srv_1", "apps": 0}));
}

/// The project goes between the reading of its move and the answer.
#[tokio::test]
async fn an_undrain_names_no_move_of_a_project_deleted_since_it_was_read() {
    let plane = plane().await;
    plane.drain().await;
    plane.state.projects.forget_project(&TeamId::first(), &named("shop")).unwrap();
    let undrained = plane.asks(Method::POST, "/v1/servers/srv_1/undrain").await;
    assert_eq!(undrained, json!({"id": "srv_1", "was_draining": true}));
}
