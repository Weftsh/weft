use weft_contracts::{
    DeploymentStatus, DeploymentView, EnvValues, FreezeView, LogLineView, LogView, MemberAdded, ProjectView,
    StopState, StoppedView, TakedownView,
};

use super::*;
use crate::done::{Changed, Stop};

#[path = "output_servers_tests.rs"]
mod servers;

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
        memory: None,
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
        stopped: None,
    }
}

/// `shop`, `state` as `said`, with a deploy under way that is to start it or none.
fn stopped(state: StopState, said: &str, starts_with: Option<&str>) -> ProjectView {
    let stopped = StoppedView {
        state,
        by: "octocat".to_owned(),
        at: 1,
        waits_for: Vec::new(),
        starts_with: starts_with.map(str::to_owned),
        said: said.to_owned(),
    };
    ProjectView { stopped: Some(stopped), ..project("shop") }
}

#[test]
fn says_that_a_project_is_stopping_or_stopped_and_then_how_to_start_it() {
    let shown = |project: ProjectView| text(&Done::Project(project));
    let stopping = "shop is being stopped by octocat: web-1 has not said yet that nothing of it runs (last heard from \
                    12 seconds ago)";
    let shop = shown(stopped(StopState::Stopping, stopping, None));
    assert!(shop.ends_with(&format!("\n  {stopping}")), "{shop}");
    let done = "shop was stopped by octocat 3 minutes ago, and nothing of it runs";
    let shop = shown(stopped(StopState::Stopped, done, None));
    assert!(shop.ends_with(&format!("\n  {done}. Start it: weft projects start shop")), "{shop}");
    let started = format!("{done}. It starts once deployment dpl_1 is live");
    let shop = shown(stopped(StopState::Stopped, &started, Some("dpl_1")));
    assert!(shop.ends_with(&format!("\n  {started}")), "{shop}");
    // Its team cannot start one that was taken down.
    let down = TakedownView {
        project: "shop".to_owned(),
        team: "team_a".to_owned(),
        by: "operator".to_owned(),
        reason: "Phishing".to_owned(),
        at: 1,
        said: "taken down by this control plane's operator: Phishing".to_owned(),
    };
    let shop = shown(ProjectView { taken_down: Some(down), ..stopped(StopState::Stopped, done, None) });
    assert!(shop.ends_with(&format!("operator: Phishing\n  {done}")), "{shop}");
}

#[test]
fn says_what_a_stop_and_a_start_did_and_that_an_app_that_ran_is_not_stopped() {
    let stopping = "shop is being stopped by octocat: web-1 has not said yet that nothing of it runs";
    let stays = "Its variables, domains and deployments stay. A push does not start it.";
    let shop = text(&Done::Stop(stopped(StopState::Stopping, stopping, None), Stop::Stopped));
    assert_eq!(shop, format!("{stopping}\n{stays}"));
    let done = "shop was stopped by octocat 3 minutes ago, and nothing of it runs";
    let shop = text(&Done::Stop(stopped(StopState::Stopped, done, None), Stop::Stopped));
    assert_eq!(shop, format!("{done}. Start it: weft projects start shop\n{stays}"));
    let started = text(&Done::Stop(project("shop"), Stop::Started));
    assert_eq!(started, "Started shop. What ran before runs again within seconds, and nothing is built.");
    assert_eq!(text(&Done::Stop(project("shop"), Stop::Ran)), "shop is not stopped.");
    assert_eq!(json(&Done::Stop(project("shop"), Stop::Ran)), json(&Done::Project(project("shop"))));
}

#[test]
fn marks_the_projects_that_are_stopping_or_stopped_in_the_list() {
    let shop = stopped(StopState::Stopping, "", None);
    let blog = ProjectView { name: "blog".to_owned(), ..stopped(StopState::Stopped, "", None) };
    let listed = text(&Done::Projects(vec![shop, blog, project("docs")]));
    assert_eq!(
        listed,
        "NAME  REPO       URL\nshop  acme/shop  https://shop.weft.test  stopping\n\
         blog  acme/shop  https://shop.weft.test  stopped\ndocs  acme/docs  https://docs.weft.test"
    );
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
        promoted_from: None,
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
        going_live: false,
        rolled_back: false,
        runs_as_production: false,
        url: format!("https://{id}.test"),
        created_at: 1,
        removed_at: None,
        removed_by: None,
        goes_at: None,
        waits: None,
        disk_writes: None,
        app: None,
        runs_on: Vec::new(),
        moving_over: None,
        also_moving_over: Vec::new(),
        switching: None,
        timeline: None,
    }
}

fn listed(list: Vec<DeploymentView>) -> Done {
    let of = crate::over_memory::ListOf { project: "shop".to_owned(), production_branch: None, now: 0 };
    Done::Deployments(of, list)
}

#[test]
fn says_what_an_app_wrote_to_its_servers_disk_and_where_such_files_belong() {
    let mut writing = deployment("rev_1", "main", DeploymentStatus::Ready, true);
    writing.disk_writes = Some(weft_domain::DiskWrites {
        files: 3,
        bytes: 5_000,
        places: vec!["data/".to_owned(), "data/uploads/".to_owned(), "db.sqlite3".to_owned()],
    });
    let printed = text(&listed(vec![writing]));
    assert!(
        printed
            .contains("writes to its server's disk: 3 files, 5 KiB, in data/, data/uploads/ and db.sqlite3"),
        "{printed}"
    );
    assert!(printed.contains("the team's bucket (`weft blobs`)"), "{printed}");
    let quiet = text(&listed(vec![deployment("rev_2", "main", DeploymentStatus::Ready, true)]));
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
    let printed = text(&listed(vec![tested]));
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
    let printed = text(&listed(vec![waiting]));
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
    let printed = text(&listed(vec![deployment("rev_2", "main", DeploymentStatus::Ready, false), live]));
    assert!(printed.ends_with("* production\nproduction was rolled back: new deploys wait until you promote one (`weft promote <project> <id>`)"), "{printed}");
}

#[test]
fn marks_the_deployment_production_serves() {
    let printed = text(&listed(vec![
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
    let printed = text(&listed(vec![failed]));
    assert!(
        printed.ends_with("failed    https://rev_3.test\n    Error: Cannot find module 'react'"),
        "{printed}"
    );
}

#[test]
fn says_what_skipped_a_deployment_under_it() {
    let mut skipped = deployment("rev_4", "docs", DeploymentStatus::Skipped, false);
    skipped.skipped = Some("vercel.json's git.deploymentEnabled turns off deploys of `docs`".into());
    let printed = text(&listed(vec![skipped]));
    assert!(
        printed.ends_with(
            "skipped   https://rev_4.test\n    skipped: vercel.json's git.deploymentEnabled turns off deploys of `docs`"
        ),
        "{printed}"
    );
}

#[test]
fn shows_the_production_legend_only_when_something_is_in_production() {
    let printed = text(&listed(vec![deployment("rev_1", "main", DeploymentStatus::Building, false)]));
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

#[test]
fn a_skipped_deployments_build_log_is_the_line_the_control_plane_says_of_it() {
    let shown = |lines| text(&Done::BuildLog("rev_1".to_owned(), LogView { lines, next: 0 }));
    let why = "Nothing was built: vercel.json's git.deploymentEnabled turns off deploys of `docs`";
    let line = LogLineView {
        seq: 0,
        revision: "rev_1".to_owned(),
        process: "build".to_owned(),
        at: 45_296_000,
        text: why.to_owned(),
    };
    assert_eq!(shown(vec![line]), format!("12:34:56  {why}"));
    assert!(shown(Vec::new()).starts_with("Nothing of rev_1's build is kept: it has not started,"));
}
