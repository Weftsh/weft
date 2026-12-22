use weft_contracts::{DeploymentStatus, DeploymentView, EnvValues, FreezeView, ProjectView};

use super::*;
use crate::done::Changed;

fn project(name: &str) -> ProjectView {
    ProjectView {
        id: format!("prj_{name}"),
        name: name.to_owned(),
        repo: format!("acme/{name}"),
        root_directory: None,
        production_branch: "main".to_owned(),
        branch_previews_enabled: true,
        auto_deploy: true,
        worker_only: false,
        uptime_alerts_enabled: true,
        uptime_recovery_alerts: true,
        downtime_alert_delay_seconds: None,
        pause_alerts_during_deploy: None,
        url: format!("https://{name}.weft.test"),
        private: false,
        freeze: Some(FreezeView {
            previews: "default".to_owned(),
            production: "default".to_owned(),
            previews_after_minutes: Some(15),
            production_after_minutes: None,
            default_previews_after_minutes: Some(15),
        }),
        build: weft_domain::ProjectBuild::default(),
        created_at: 1,
        production: None,
        newest: None,
        taken_down: None,
    }
}

#[test]
fn prints_each_build_setting_a_space_from_its_name_however_long_that_is() {
    let mut shop = project("shop");
    shop.build.set(weft_domain::BuildSetting::Dockerfile, "docker/web").unwrap();
    shop.build.set(weft_domain::BuildSetting::Node, "22").unwrap();
    let shown = text(&Done::Project(shop));
    assert!(shown.contains("\n  dockerfile docker/web\n") && shown.contains("\n  node    22"), "{shown}");
}

#[test]
fn prints_a_created_project_with_its_url() {
    assert_eq!(
        text(&Done::Created(project("shop"))),
        "Created shop\n  repo    acme/shop\n  root    (the repository's root)\n  branch  main\n  \
         url     https://shop.weft.test\n  previews  on\n  auto-deploy  on\n  worker-only  off\n  \
         freeze  previews after 15 idle minutes (default); production stays on (default)\n  \
         build   (the repository's or its framework's)"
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
    let freeze = Changed { next_deploy: false, freeze: true, branch_previews: false };
    let printed = text(&Done::Updated(shop.clone(), freeze));
    assert!(printed.starts_with("Updated shop: from now\n"), "{printed}");
    assert!(
        printed.contains("freeze  previews stay on; production after 1 idle minute\n  build"),
        "{printed}"
    );
    let both = text(&Done::Updated(
        shop.clone(),
        Changed { next_deploy: true, freeze: true, branch_previews: false },
    ));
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
        commit_title: None,
        commit_body: None,
        status,
        error: None,
        skipped: None,
        warnings: Vec::new(),
        running: None,
        smoke: None,
        production,
        rolled_back: false,
        url: format!("https://{id}.test"),
        created_at: 1,
        waits: None,
        disk_writes: None,
        app: None,
        runs_on: Vec::new(),
        timeline: None,
    }
}

#[test]
fn says_what_an_app_wrote_to_its_servers_disk_and_where_such_files_belong() {
    let mut writing = deployment("rev_1", "main", DeploymentStatus::Ready, true);
    writing.disk_writes = Some(weft_domain::DiskWrites {
        files: 3,
        bytes: 5_000,
        places: vec!["data/".to_owned(), "data/uploads/".to_owned(), "db.sqlite3".to_owned()],
    });
    let printed = text(&Done::Deployments(vec![writing]));
    assert!(
        printed
            .contains("writes to its server's disk: 3 files, 5 KiB, in data/, data/uploads/ and db.sqlite3"),
        "{printed}"
    );
    assert!(printed.contains("the team's bucket (`weft blobs`)"), "{printed}");
    let quiet = text(&Done::Deployments(vec![deployment("rev_2", "main", DeploymentStatus::Ready, true)]));
    assert!(!quiet.contains("disk"), "{quiet}");
}

#[test]
fn says_how_a_preview_answered_its_smoke_test_and_where_its_screenshot_is() {
    let mut tested = deployment("rev_1", "feature/login", DeploymentStatus::Ready, false);
    tested.smoke = Some(weft_domain::SmokeTest {
        status: Some(200),
        millis: 312,
        note: None,
        screenshot: Some(weft_domain::ScreenshotToken::parse("0123456789abcdef0123456789abcdef").unwrap()),
    });
    let printed = text(&Done::Deployments(vec![tested]));
    assert!(
        printed.ends_with(
            "\n    smoke test: GET / answered 200 in 312 ms, screenshot at \
             https://rev_1.test/_weft/screenshots/0123456789abcdef0123456789abcdef.png"
        ),
        "{printed}"
    );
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
        crate::output_env::dotenv("shop", &values),
        "# weft env pull shop --environment production\n\
         DATABASE_URL=postgres://u:p@db:5432/shop?sslmode=require\n\
         GREETING=\"hello world\"\n\
         TRICKY=\"say \\\"hi\\\"\nthen \\$HOME\\\\\""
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
        status: None,
        status_detail: None,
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
    let two = ServerDrained { apps: 2, repoint: Vec::new(), ..drained.clone() };
    assert_eq!(
        text(&Done::ServerDrained(two)),
        "Moving shop from srv_1 to srv_2: srv_1 is draining, and its other app moves after it."
    );
    let empty = ServerDrained { apps: 0, moving: None, repoint: Vec::new(), ..drained };
    assert_eq!(text(&Done::ServerDrained(empty)), "srv_1 is draining, and runs no apps.");
}

#[test]
fn says_a_server_takes_apps_again_and_which_move_goes_on() {
    use weft_contracts::{MoveView, ServerUndrained};
    let moving = MoveView {
        id: "mov_1".to_owned(),
        app: "shop's production".to_owned(),
        from: "srv_1".to_owned(),
        to: "srv_2".to_owned(),
        phase: "staged".to_owned(),
    };
    let undrained = ServerUndrained { id: "srv_1".to_owned(), was_draining: true, moving: Some(moving) };
    assert_eq!(
        text(&Done::ServerUndrained(undrained.clone())),
        "srv_1 takes apps again. shop's production still moves to srv_2, as it had begun to; nothing more moves off \
         srv_1."
    );
    let idle = ServerUndrained { moving: None, ..undrained.clone() };
    assert_eq!(
        text(&Done::ServerUndrained(idle)),
        "srv_1 takes apps again. The apps already moved off it stay moved."
    );
    let active = ServerUndrained { was_draining: false, moving: None, ..undrained };
    assert_eq!(text(&Done::ServerUndrained(active)), "srv_1 was not draining: it takes apps.");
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
        status: None,
        status_detail: None,
    };
    let removed = ServerRemoved {
        id: "srv_1".to_owned(),
        taken_off: true,
        left: None,
        repoint: vec![domain.clone()],
        bucket_key: None,
    };
    assert_eq!(
        text(&Done::ServerRemoved(removed)),
        "Removed srv_1 and took Weft off it.\nexample.com still pointed at srv_1: point its A record at 203.0.113.2"
    );
    let gone = CloudServerDestroyed {
        id: "srv_2".to_owned(),
        provider: "hetzner".to_owned(),
        repoint: Vec::new(),
        bucket_key: None,
    };
    assert_eq!(text(&Done::CloudServerDestroyed(gone.clone())), "Destroyed srv_2 in hetzner.");
    let unsaid = DomainView { records: Vec::new(), ..domain };
    let pointed = CloudServerDestroyed { repoint: vec![unsaid], ..gone };
    assert!(text(&Done::CloudServerDestroyed(pointed)).ends_with("whose agent has not said its address yet"));
}

/// Where anyone may sign up someone added is asked, and says yes at an address only this answer gives.
#[test]
fn says_where_someone_asked_onto_the_team_says_yes_and_who_has_not_yet() {
    let added = |added, join_at: Option<&str>| {
        text(&Done::MemberAdded(MemberAdded {
            login: "bob".to_owned(),
            added,
            join_at: join_at.map(str::to_owned),
        }))
    };
    let at = Some("https://cp.weft.test/v1/auth/join");
    let on = "onto your team: they are on it once they say yes at https://cp.weft.test/v1/auth/join";
    assert_eq!(added(true, at), format!("bob is asked {on}"));
    assert_eq!(added(false, at), format!("bob has been asked, and has not said yes yet, {on}"));
    assert_eq!(added(false, None), "bob is a member already.");
    // A control plane from before there was asking says neither, and everyone it lists is on the team.
    let listed: MemberList = serde_json::from_str(
        r#"{"members":[{"login":"alice","added_at":1},{"login":"bob","added_at":2,"invited_by":"alice"}]}"#,
    )
    .unwrap();
    assert_eq!(text(&Done::Members(listed)), "alice\nbob (asked by alice, not on the team yet)");
}

/// The line of a key to take off by hand stays last: it is copied whole.
#[test]
fn says_what_to_do_about_the_buckets_key_a_server_that_left_was_handed() {
    use weft_contracts::{BucketKeyHeld, CloudServerDestroyed, ServerRemoved};
    let held = Some(BucketKeyHeld {
        bucket: "acme-weft".to_owned(),
        access_key_id: "AKIAACME".to_owned(),
        advice: "srv_1 could read the key AKIAACME: make a new one".to_owned(),
    });
    let said = "srv_1 could read the key AKIAACME: make a new one.";
    let removed = ServerRemoved {
        id: "srv_1".to_owned(),
        taken_off: true,
        left: Some("remove this line:\n  ssh-ed25519 AAAA".to_owned()),
        repoint: Vec::new(),
        bucket_key: held.clone(),
    };
    assert_eq!(
        text(&Done::ServerRemoved(removed)),
        format!("Removed srv_1 and took Weft off it.\n{said}\nremove this line:\n  ssh-ed25519 AAAA")
    );
    let gone = CloudServerDestroyed {
        id: "srv_1".to_owned(),
        provider: "hetzner".to_owned(),
        repoint: Vec::new(),
        bucket_key: held,
    };
    assert_eq!(text(&Done::CloudServerDestroyed(gone)), format!("Destroyed srv_1 in hetzner.\n{said}"));
}
