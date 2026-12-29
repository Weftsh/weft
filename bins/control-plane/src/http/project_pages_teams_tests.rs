//! What `projects.get` and `deployments.list` say of each project of a team with a row of every kind the two are made of,
//! beside another team whose projects have the same names.

use std::sync::Arc;
use std::time::Duration;

use axum::Router;
use axum::http::Method;
use serde_json::{Value, json};
use weft_adapter_fakes::MemoryResolver;
use weft_domain::{
    Awake, BuildEnd, DiskWrites, ProjectId, RevisionId, ServerApp, ServerApps, StandsInFor, Timestamp,
};
use weft_ports::{AppStateStore, DeletedBranches, DiskWriteStore};

use super::project_list_teams_tests::{Deployed, plane};
use super::server_list_teams_tests::NOW;
use super::tests::{call, state};
use crate::state::{AppState, Stores};

/// What `octocat`'s team is told where it is alone, a call a line with its status and its answer. `WEFT_WRITE=1` writes it.
const OCTOCATS: &str = include_str!("project_pages_teams_tests.txt");

/// What the projects of both teams begin with.
const PREFIX: &str = "acme";

/// A team as `projects.list` is tried with (`Deployed`), whose `shop` is spread from `home` to `more` and `far`. It
/// had a newer deployment live and was rolled back, had that one promoted, and was rolled back again:
/// - `home` serves the older one, asleep;
/// - `more` is catching up, and serves the newer in its place;
/// - `far` says nothing of it, and sends its visitors on.
///
/// `later` has the preview of a branch deleted on GitHub.
///
/// The older wrote to the disks of two servers, and the newer did longer ago than a measure holds.
pub(super) struct Paged<'a, S: Stores> {
    deployed: Deployed<'a, S>,
    /// The answers to the two rollbacks and the promotion between them.
    moved: Vec<(String, Value)>,
}

impl<'a, S: Stores> Paged<'a, S> {
    pub(super) async fn of(plane: &'a (AppState<S>, Router, Arc<MemoryResolver>), login: &'a str) -> Self {
        let deployed = Deployed::with_names(plane, login, PREFIX).await;
        let (state, team, shop) = (&plane.0, &deployed.team, &deployed.shop);
        let older = state.deployments().list(shop).await.unwrap().production.unwrap();
        let newer = deployed.deploys("shop").await;
        let built = BuildEnd::Ready;
        state.deployments().finish(shop, &newer, built, Vec::new(), None, None).await.unwrap();
        team.calls_in("far", 7, NOW).await;
        team.spreads(shop, "far").await;

        let instead = StandsInFor { revision: older.to_string(), failed: None };
        let more = ServerApp { stands_in_for: Some(instead), ..app(shop, &newer, Awake::Running) };
        for (server, apps) in
            [("home", vec![app(shop, &older, Awake::Frozen)]), ("more", vec![more]), ("far", Vec::new())]
        {
            let said = ServerApps { server: team.server(server), at: NOW, apps, tls: Default::default() };
            state.app_states.record(&team.id, said).await.unwrap();
        }
        let day_before = NOW.minus(Duration::from_secs(86_400));
        let writes = [("home", &older, NOW, 3), ("more", &older, NOW, 4), ("far", &newer, day_before, 5)];
        for (server, revision, at, files) in writes {
            let wrote = DiskWrites { files, bytes: 1_000, places: vec![format!("{login}/{server}/")] };
            let server = team.server(server).to_string();
            let measured = vec![(revision.to_string(), wrote)];
            state.disk_writes.record(shop, &server, measured, at.as_millis()).await.unwrap();
        }

        let branch = "feature/login";
        let later = state.projects().get(&team.id, &team.called("later")).await.unwrap();
        let (preview, _) = state.builds().deploy(&later, branch, None).await.unwrap();
        state
            .deployments()
            .finish(&later.id, &preview.id, BuildEnd::Ready, Vec::new(), None, None)
            .await
            .unwrap();
        state.deployments.branch_deleted(&later.id, branch, NOW).await.unwrap();

        let mut paged = Self { deployed, moved: Vec::new() };
        for step in ["rollback".to_owned(), format!("deployments/{newer}/promote"), "rollback".to_owned()] {
            let path = format!("{}/{step}", paged.deployed.path("shop"));
            let answer = paged.deployed.ask(Method::POST, &path, None).await;
            paged.moved.push((path, answer));
        }
        paged
    }

    /// What the team is told, a call a line: how `shop` was moved, both pages of every project, and those of a name it
    /// has no project of.
    pub(super) async fn told(&self) -> String {
        let mut told: Vec<String> =
            self.moved.iter().map(|(path, answer)| format!("{path} 200 {answer}")).collect();
        let Deployed { team, app, .. } = &self.deployed;
        for project in ["blog", "docs", "later", "shop", "wiki", "nothing", "Not-A-Name"] {
            for page in ["", "/deployments"] {
                let path = format!("{}{page}", self.deployed.path(project));
                let (status, answer) =
                    call(app, Method::GET, &format!("/v1/{path}"), None, Some(&team.token)).await;
                told.push(format!("{path} {} {answer}", status.as_u16()));
            }
        }
        told.join("\n") + "\n"
    }
}

fn app(project: &ProjectId, revision: &RevisionId, awake: Awake) -> ServerApp {
    ServerApp {
        project: project.clone(),
        revision: revision.to_string(),
        awake,
        last_visit: Some(Timestamp::from_millis(NOW.as_millis() - 60_000)),
        freeze_after: Some(Duration::from_secs(900)),
        stands_in_for: None,
        over_memory: None,
    }
}

/// The JSON of the line of `told` for `path`.
fn line<'t>(told: &'t str, path: &str) -> &'t str {
    let of_it = |line: &'t str| line.strip_prefix(path)?.strip_prefix(" 200 ");
    told.lines().find_map(of_it).unwrap_or_else(|| panic!("no {path}: {told}"))
}

#[tokio::test]
async fn each_page_of_a_project_says_the_same_beside_a_team_whose_projects_have_the_same_names() {
    let plane = plane(state());
    let octocat = Paged::of(&plane, "octocat").await;
    let alone = octocat.told().await;
    if std::env::var_os("WEFT_WRITE").is_some() {
        let file = concat!(env!("CARGO_MANIFEST_DIR"), "/src/http/project_pages_teams_tests.txt");
        std::fs::write(file, &alone).unwrap();
        return;
    }
    assert_eq!(alone, OCTOCATS);
    let hubot = Paged::of(&plane, "hubot").await;
    assert_eq!(octocat.told().await, alone, "beside another team");
    let theirs = hubot.told().await;
    assert!(!theirs.contains("octocat"), "{theirs}");
    assert_eq!(theirs.lines().count(), alone.lines().count());

    // What the lines say, for who reads this and not them.
    let deployments: Value = serde_json::from_str(line(&alone, "projects/acme-shop/deployments")).unwrap();
    let [newer, waiting, live] = deployments.as_array().unwrap().as_slice() else { panic!("{deployments}") };
    assert_eq!(live["production"], true, "{live}");
    assert_eq!(live["rolled_back"], true, "{live}");
    let spread = [("home", "home"), ("far", "sending on"), ("more", "catching up")];
    let runs_on =
        spread.map(|(on, runs_as)| json!({"server": format!("srv_octocat_{on}"), "runs_as": runs_as}));
    assert_eq!(live["runs_on"], Value::from(runs_on.to_vec()));
    assert_eq!(live["app"]["state"], "frozen", "{live}");
    assert_eq!(live["disk_writes"]["files"], 7, "{live}");
    assert_eq!(live["url"], "https://www.octocat-shop.example");
    let later: Value = serde_json::from_str(line(&alone, "projects/acme-later/deployments")).unwrap();
    assert_eq!(later[0]["goes_at"], NOW.as_millis(), "{later}");
    assert!(newer.get("disk_writes").is_none(), "{newer}");
    assert!(waiting["waits"].as_str().unwrap().starts_with("srv_octocat_home is building acme-blog"));
}
