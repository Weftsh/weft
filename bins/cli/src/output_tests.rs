use weft_contracts::{DeploymentStatus, DeploymentView, FreezeView, ServerView};

use super::*;
use crate::done::Changed;

fn project(name: &str) -> ProjectView {
    ProjectView {
        id: format!("prj_{name}"),
        name: name.to_owned(),
        repo: format!("acme/{name}"),
        root_directory: None,
        production_branch: "main".to_owned(),
        url: format!("https://{name}.weft.test"),
        freeze: Some(FreezeView {
            previews: "default".to_owned(),
            production: "default".to_owned(),
            previews_after_minutes: Some(15),
            production_after_minutes: None,
            default_previews_after_minutes: Some(15),
        }),
        created_at: 1,
        production: None,
        newest: None,
    }
}

#[test]
fn prints_a_created_project_with_its_url() {
    assert_eq!(
        text(&Done::Created(project("shop"))),
        "Created shop\n  repo    acme/shop\n  root    (the repository's root)\n  branch  main\n  \
         url     https://shop.weft.test\n  freeze  previews after 15 idle minutes (default); production stays on \
         (default)"
    );
}

#[test]
fn says_when_a_projects_apps_freeze() {
    let mut shop = project("shop");
    shop.freeze = Some(FreezeView {
        previews: "never".to_owned(),
        production: "1".to_owned(),
        previews_after_minutes: None,
        production_after_minutes: Some(1),
        default_previews_after_minutes: Some(15),
    });
    let freeze = Changed { next_deploy: false, freeze: true };
    let printed = text(&Done::Updated(shop.clone(), freeze));
    assert!(printed.starts_with("Updated shop: from now\n"), "{printed}");
    assert!(printed.ends_with("freeze  previews stay on; production after 1 idle minute"), "{printed}");
    let both = text(&Done::Updated(shop.clone(), Changed { next_deploy: true, freeze: true }));
    assert!(both.starts_with("Updated shop: when it freezes from now, the rest from its next deploy\n"));
    shop.freeze = None;
    let mut older = serde_json::to_value(&shop).unwrap();
    older.as_object_mut().unwrap().remove("production_branch");
    let older: ProjectView = serde_json::from_value(older).unwrap();
    assert_eq!(older.production_branch, "main", "a control plane older than decision 0065 deploys main");
    let older: ProjectView = serde_json::from_str(&serde_json::to_string(&shop).unwrap()).unwrap();
    assert!(
        !text(&Done::Updated(older, freeze)).contains("freeze"),
        "a control plane that does not say is not guessed at"
    );
}

#[test]
fn lines_projects_up_in_columns() {
    let printed = text(&Done::Projects(vec![project("shop"), project("blog-v2")]));
    assert_eq!(
        printed,
        "NAME     REPO          URL\nshop     acme/shop     https://shop.weft.test\nblog-v2  acme/blog-v2  https://blog-v2.weft.test"
    );
}

#[test]
fn says_what_to_do_when_there_are_no_projects() {
    assert!(text(&Done::Projects(vec![])).contains("weft projects create"));
}

fn deployment(id: &str, branch: &str, status: DeploymentStatus, production: bool) -> DeploymentView {
    DeploymentView {
        id: id.to_owned(),
        branch: branch.to_owned(),
        commit: None,
        status,
        error: None,
        skipped: None,
        warnings: Vec::new(),
        production,
        rolled_back: false,
        url: format!("https://{id}.test"),
        created_at: 1,
        waits: None,
    }
}

#[test]
fn says_why_a_build_waits_for_a_server() {
    let mut waiting = deployment("rev_1", "main", DeploymentStatus::Building, false);
    waiting.waits = Some("no server labelled `prod` has 512 MB free (the most free is 0 MB)".to_owned());
    let printed = text(&Done::Deployments(vec![waiting]));
    assert!(
        printed.ends_with(
            "\n    waiting for a server: no server labelled `prod` has 512 MB free (the most free is 0 MB)"
        ),
        "{printed}"
    );
}

#[test]
fn says_when_production_was_rolled_back_and_how_builds_go_live_again() {
    let mut live = deployment("rev_1", "main", DeploymentStatus::Ready, true);
    live.rolled_back = true;
    let printed =
        text(&Done::Deployments(vec![deployment("rev_2", "main", DeploymentStatus::Ready, false), live]));
    assert!(printed.ends_with("* production\nproduction was rolled back: new deploys wait until you promote one (`weft promote <project> <id>`)"), "{printed}");
}

#[test]
fn marks_the_deployment_production_serves() {
    let printed = text(&Done::Deployments(vec![
        deployment("rev_2", "feature/x", DeploymentStatus::Building, false),
        deployment("rev_1", "main", DeploymentStatus::Ready, true),
    ]));
    assert_eq!(
        printed,
        "  ID     BRANCH     STATUS    URL\n  rev_2  feature/x  building  https://rev_2.test\n* rev_1  main       ready     https://rev_1.test\n* production"
    );
}

#[test]
fn shows_each_server_with_how_long_ago_it_called() {
    let server = |id: &str, status: &str, last_seen: u64| ServerView {
        id: id.to_owned(),
        agent_version: "0.1.0".to_owned(),
        status: status.to_owned(),
        host: None,
        first_seen: 0,
        last_seen,
        memory_mb: None,
        address: None,
        reserved_mb: 0,
        apps: Vec::new(),
        labels: Vec::new(),
        add_key: None,
        ssh_key: None,
    };
    let printed = text(&Done::Servers(
        vec![server("srv_1", "online", 95_000), server("srv_2", "offline", 40_000)],
        100_000,
    ));
    assert_eq!(
        printed,
        "ID     AGENT  STATUS   LAST SEEN\nsrv_1  0.1.0  online   5s ago\nsrv_2  0.1.0  offline  1m ago"
    );
    // A server removed before its agent ever called was never seen, not seen at the epoch.
    let mut buried = server("srv_3", "removed", 0);
    buried.agent_version = "-".to_owned();
    let printed = text(&Done::Servers(vec![buried], 1_764_806_400_000));
    assert_eq!(printed, "ID     AGENT  STATUS   LAST SEEN\nsrv_3  -      removed  never");
    let mut busy = server("srv_1", "online", 95_000);
    (busy.memory_mb, busy.reserved_mb) = (Some(3936), 768);
    busy.apps = vec!["shop".to_owned(), "shop previews".to_owned()];
    let mut idle = server("srv_2", "online", 95_000);
    idle.memory_mb = Some(1983);
    idle.labels = vec!["preview".to_owned()];
    let printed = text(&Done::Servers(vec![busy, idle], 100_000));
    assert_eq!(
        printed,
        "ID     AGENT  STATUS  LAST SEEN  MEMORY\nsrv_1  0.1.0  online  5s ago     768/3936 MB\n    shop, shop previews\nsrv_2  0.1.0  online  5s ago     0/1983 MB\n    takes preview"
    );
}

#[test]
fn shows_where_each_server_is_once_one_says() {
    let server = |id: &str, address: Option<&str>| ServerView {
        id: id.to_owned(),
        agent_version: "0.1.0".to_owned(),
        status: "online".to_owned(),
        host: None,
        first_seen: 0,
        last_seen: 95_000,
        memory_mb: Some(1983),
        address: address.map(str::to_owned),
        reserved_mb: 0,
        apps: Vec::new(),
        labels: Vec::new(),
        add_key: None,
        ssh_key: None,
    };
    let printed =
        text(&Done::Servers(vec![server("srv_1", Some("203.0.113.7")), server("srv_2", None)], 100_000));
    assert_eq!(
        printed,
        "ID     AGENT  STATUS  LAST SEEN  ADDRESS      MEMORY\nsrv_1  0.1.0  online  5s ago     203.0.113.7  0/1983 MB\nsrv_2  0.1.0  online  5s ago                  0/1983 MB"
    );
}

#[test]
fn says_why_a_deployment_failed_under_it() {
    let mut failed = deployment("rev_3", "main", DeploymentStatus::Failed, false);
    failed.error =
        Some("`npm run build` exited with 1:\n> next build\nError: Cannot find module 'react'\n".into());
    let printed = text(&Done::Deployments(vec![failed]));
    assert!(
        printed.ends_with("failed    https://rev_3.test\n    Error: Cannot find module 'react'"),
        "{printed}"
    );
}

#[test]
fn says_what_skipped_a_deployment_under_it() {
    let mut skipped = deployment("rev_4", "docs", DeploymentStatus::Skipped, false);
    skipped.skipped = Some("vercel.json's git.deploymentEnabled turns off deploys of `docs`".into());
    let printed = text(&Done::Deployments(vec![skipped]));
    assert!(
        printed.ends_with(
            "skipped   https://rev_4.test\n    skipped: vercel.json's git.deploymentEnabled turns off deploys of `docs`"
        ),
        "{printed}"
    );
}

#[test]
fn shows_the_production_legend_only_when_something_is_in_production() {
    let printed =
        text(&Done::Deployments(vec![deployment("rev_1", "main", DeploymentStatus::Building, false)]));
    assert!(!printed.contains("* production"), "{printed}");
}

#[test]
fn prints_json_a_program_can_read_back() {
    let printed = json(&Done::Project(project("shop")));
    assert_eq!(serde_json::from_str::<ProjectView>(&printed).unwrap(), project("shop"));
}

#[test]
fn writes_a_dotenv_file_quoting_only_what_needs_it() {
    let values = EnvValues {
        environment: "production".to_owned(),
        values: [
            ("DATABASE_URL", "postgres://u:p@db:5432/shop?sslmode=require"),
            ("GREETING", "hello world"),
            ("TRICKY", "say \"hi\"\nthen $HOME\\"),
        ]
        .into_iter()
        .map(|(k, v)| (k.to_owned(), v.to_owned()))
        .collect(),
    };
    assert_eq!(
        dotenv("shop", &values),
        "# weft env pull shop --environment production\n\
         DATABASE_URL=postgres://u:p@db:5432/shop?sslmode=require\n\
         GREETING=\"hello world\"\n\
         TRICKY=\"say \\\"hi\\\"\\nthen \\$HOME\\\\\""
    );
}

#[test]
fn says_what_a_drain_began_and_each_record_to_change_by_hand_last() {
    use weft_contracts::{DomainRecord, DomainView, MoveView, ServerDrained};
    let moving = MoveView {
        id: "mov_1".to_owned(),
        app: "shop".to_owned(),
        from: "srv_1".to_owned(),
        to: "srv_2".to_owned(),
        phase: "booked".to_owned(),
    };
    let record = DomainRecord {
        kind: "A".to_owned(),
        name: "@".to_owned(),
        zone: "example.com".to_owned(),
        value: "203.0.113.2".to_owned(),
    };
    let domain = |records| DomainView {
        domain: "example.com".to_owned(),
        url: "https://example.com".to_owned(),
        records,
    };
    let drained = ServerDrained {
        id: "srv_1".to_owned(),
        apps: 1,
        moving: Some(moving),
        repoint: vec![domain(vec![record])],
    };
    assert_eq!(
        text(&Done::ServerDrained(drained.clone())),
        "Moving shop from srv_1 to srv_2.\npoint example.com's A record at srv_2's address, 203.0.113.2"
    );
    let no_address = ServerDrained { repoint: vec![domain(Vec::new())], ..drained.clone() };
    assert!(text(&Done::ServerDrained(no_address)).ends_with("which its agent has not said yet"));
    let more = ServerDrained { apps: 3, repoint: Vec::new(), ..drained.clone() };
    assert_eq!(
        text(&Done::ServerDrained(more)),
        "Moving shop from srv_1 to srv_2: srv_1 is draining, and its other 2 apps move after it, one at a time."
    );
    let empty = ServerDrained { apps: 0, moving: None, repoint: Vec::new(), ..drained };
    assert_eq!(text(&Done::ServerDrained(empty)), "srv_1 is draining, and runs no apps.");
}

#[test]
fn says_which_domain_still_pointed_at_a_server_removed_or_destroyed_last() {
    use weft_contracts::{CloudServerDestroyed, DomainRecord, DomainView, ServerRemoved};
    let record = DomainRecord {
        kind: "A".to_owned(),
        name: "@".to_owned(),
        zone: "example.com".to_owned(),
        value: "203.0.113.2".to_owned(),
    };
    let domain = DomainView {
        domain: "example.com".to_owned(),
        url: "https://example.com".to_owned(),
        records: vec![record],
    };
    let removed =
        ServerRemoved { id: "srv_1".to_owned(), taken_off: true, left: None, repoint: vec![domain.clone()] };
    assert_eq!(
        text(&Done::ServerRemoved(removed)),
        "Removed srv_1 and took Weft off it.\nexample.com still pointed at srv_1: point its A record at 203.0.113.2"
    );
    let gone =
        CloudServerDestroyed { id: "srv_2".to_owned(), provider: "hetzner".to_owned(), repoint: Vec::new() };
    assert_eq!(text(&Done::CloudServerDestroyed(gone.clone())), "Destroyed srv_2 in hetzner.");
    let unsaid = DomainView { records: Vec::new(), ..domain };
    let pointed = CloudServerDestroyed { repoint: vec![unsaid], ..gone };
    assert!(text(&Done::CloudServerDestroyed(pointed)).ends_with("whose agent has not said its address yet"));
}
