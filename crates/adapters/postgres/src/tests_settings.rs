//! A project's settings changed by many requests at once.

use super::{fresh, run};

/// Real concurrency: ten people each given a preview at the same moment are all let in. Each change was made to what its
/// request had read before it, so the last one written undid the others: two people taken off at once left one on.
#[test]
fn keeps_every_change_to_who_may_open_a_project_when_many_are_made_at_once() {
    run(async {
        let (stores, ()) = fresh().await;
        let project = weft_testkit::project_store::project("prj_a", "team_1", "shop");
        weft_ports::ProjectStore::create(&stores, project.clone()).await.unwrap();
        let project = project.id;
        let changes = (0..10).map(|n| {
            let (stores, project) = (stores.clone(), project.clone());
            tokio::spawn(async move {
                let grantee = weft_domain::Grantee::User(format!("person-{n}"));
                let mut allow = |settings: &mut weft_ports::Settings| settings.access.allow(&grantee);
                weft_ports::ProjectStore::change_settings(&stores, &project, &mut allow).await.unwrap();
            })
        });
        let changes: Vec<_> = changes.collect();
        for change in changes {
            change.await.unwrap();
        }
        let kept = weft_ports::ProjectStore::by_id(&stores, &project).await.unwrap().unwrap();
        assert_eq!(kept.access.github_users.len(), 10);
    });
}

/// A newer release kept a build setting this one cannot read. Changing when the project freezes, or who may open it,
/// leaves it for the release that can.
#[test]
fn leaves_the_settings_nobody_changed_as_they_are_kept() {
    run(async {
        let (stores, ()) = fresh().await;
        let project = weft_testkit::project_store::project("prj_a", "team_1", "shop");
        weft_ports::ProjectStore::create(&stores, project.clone()).await.unwrap();
        let newer = r#"{"framework":{"named":"of a newer release"}}"#;
        let write = "UPDATE projects SET build_settings = $1";
        sqlx::query(write).bind(newer).execute(&stores.pool).await.unwrap();
        let person = weft_domain::Grantee::User("ada".to_owned());
        let mut allow = |settings: &mut weft_ports::Settings| settings.access.allow(&person);
        weft_ports::ProjectStore::change_settings(&stores, &project.id, &mut allow).await.unwrap();
        let mut freeze = |settings: &mut weft_ports::Settings| {
            settings.freeze.previews = weft_domain::FreezeAfter::Never;
            true
        };
        weft_ports::ProjectStore::change_settings(&stores, &project.id, &mut freeze).await.unwrap();
        let kept: Option<String> =
            sqlx::query_scalar("SELECT build_settings FROM projects").fetch_one(&stores.pool).await.unwrap();
        assert_eq!(kept.as_deref(), Some(newer));
        let found = weft_ports::ProjectStore::by_id(&stores, &project.id).await.unwrap().unwrap();
        assert_eq!(found.freeze.previews, weft_domain::FreezeAfter::Never);
        assert_eq!(found.access.github_users.len(), 1);
    });
}

/// The columns hold what `MemoryFigure` reads and nothing else, whoever writes them.
#[test]
fn keeps_no_memory_figure_outside_what_weft_gives_an_app() {
    run(async {
        let (stores, ()) = fresh().await;
        let project = weft_testkit::project_store::project("prj_a", "team_1", "shop");
        weft_ports::ProjectStore::create(&stores, project).await.unwrap();
        for (update, taken) in [
            ("UPDATE projects SET memory_production_mb = 127", false),
            ("UPDATE projects SET memory_production_mb = 65537", false),
            ("UPDATE projects SET memory_previews_mb = 127", false),
            ("UPDATE projects SET memory_previews_mb = 65537", false),
            ("UPDATE projects SET memory_production_mb = 128, memory_previews_mb = 65536", true),
        ] {
            assert_eq!(sqlx::query(update).execute(&stores.pool).await.is_ok(), taken, "{update}");
        }
    });
}

/// During a deploy the control plane of the release before runs beside this one, on the same tables. What it writes names
/// none of the new columns, in its own words here: what it adds reads as the default, and what it changes leaves them.
#[test]
fn the_release_before_writes_beside_the_memory_figures() {
    run(async {
        let (stores, ()) = fresh().await;
        let before = async |statement: &'static str| {
            let done = sqlx::query(statement).execute(&stores.pool).await.unwrap();
            assert_eq!(done.rows_affected(), 1, "{statement}");
        };
        before("INSERT INTO projects (id, team, name, repo, created_at) VALUES ('prj_a', 'team_1', 'shop', 'acme/shop', 1)").await;
        let id = weft_domain::ProjectId::parse("prj_a").unwrap();
        let kept = async || weft_ports::ProjectStore::by_id(&stores, &id).await.unwrap().unwrap();
        assert_eq!(kept().await.memory, weft_domain::MemoryFigures::default());
        let figure = weft_domain::MemoryFigure::parse("2048").unwrap();
        let mut set = |settings: &mut weft_ports::Settings| {
            settings.memory.production = figure;
            true
        };
        weft_ports::ProjectStore::change_settings(&stores, &id, &mut set).await.unwrap();
        before("UPDATE projects SET freeze_previews_minutes = 0, freeze_production_minutes = NULL WHERE id = 'prj_a'").await;
        assert_eq!(kept().await.memory.production, figure);
        assert_eq!(kept().await.freeze.previews, weft_domain::FreezeAfter::Never);

        let call = "INSERT INTO servers (id, team, agent_version, first_seen, last_seen, takes_spreads) \
                    VALUES ('srv_1', 'team_1', '0.4.0', 1, 1, true) ON CONFLICT (id) DO UPDATE SET \
                    agent_version = EXCLUDED.agent_version, last_seen = EXCLUDED.last_seen, \
                    takes_spreads = EXCLUDED.takes_spreads WHERE servers.team = EXCLUDED.team";
        before(call).await;
        let team = weft_domain::TeamId::parse("team_1").unwrap();
        let server = async || weft_ports::ServerStore::list(&stores, &team).await.unwrap().remove(0);
        assert!(!server().await.takes_memory, "it says nothing of figures, so the server takes none");
        let report =
            weft_domain::AgentReport { takes_memory: true, ..weft_domain::AgentReport::new("0.5.0", None) };
        let id = weft_domain::ServerId::parse("srv_1").unwrap();
        let now = weft_domain::Timestamp::from_millis(2);
        weft_ports::ServerStore::seen(&stores, &id, &team, &report, now).await.unwrap();
        before(call).await;
        assert!(server().await.takes_memory, "as the agent said to this release");
    });
}
