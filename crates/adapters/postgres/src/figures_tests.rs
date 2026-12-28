//! A deploy whose app's say or move this release cannot read is not handed out, which is not a database that does not
//! answer.

use weft_domain::{
    AgentReport, EnvTarget, MemoryFigure, MemoryFigures, NotHanded, Placement, ProjectId, RevisionId,
    ServerId, TeamId, Timestamp, Wants,
};
use weft_ports::{FigureStore as _, ServerStore as _};
use weft_testkit::{heard_on_every_thread, traced_through};

use crate::PgStores;
use crate::tests::{fresh, run};

fn at(ms: u64) -> Timestamp {
    Timestamp::from_millis(ms)
}

/// srv_1 asks for a deploy of `project`'s production that needs 1024 MB.
fn wants(project: &str) -> Wants {
    Wants {
        project: ProjectId::parse(project).unwrap(),
        environment: EnvTarget::Production,
        server: ServerId::parse("srv_1").unwrap(),
        deploy: RevisionId::parse("rev_1").unwrap(),
        made_at: at(5),
        figures: MemoryFigures { production: MemoryFigure::parse("1024").unwrap(), ..Default::default() },
    }
}

/// srv_1, with `project`'s production and 512 MB for it.
async fn placed(stores: &PgStores, project: &str) {
    let report = AgentReport { takes_memory: true, ..AgentReport::new("0.1.0", Some(8192)) };
    let Wants { project, environment, server, .. } = wants(project);
    assert!(stores.seen(&server, &TeamId::first(), &report, at(1)).await.unwrap());
    let app = Placement { project, environment, server, memory_mb: 512, placed_at: at(2) };
    assert!(stores.place(app).await.unwrap().is_some());
}

async fn sql(stores: &PgStores, statement: &'static str) {
    assert_eq!(sqlx::query(statement).execute(&stores.pool).await.unwrap().rows_affected(), 1, "{statement}");
}

#[test]
fn an_app_whose_say_or_move_nobody_can_read_is_handed_nothing_until_it_reads() {
    let records = [
        (
            "shop_say",
            "placements",
            "UPDATE placements SET say_deploy = 'bad id', say_made_at = 1, say_memory_mb = 512 \
             WHERE project = 'shop_say'",
            "UPDATE placements SET say_deploy = NULL, say_made_at = NULL, say_memory_mb = NULL \
             WHERE project = 'shop_say'",
        ),
        (
            "shop_move",
            "moves",
            "INSERT INTO moves (id, team, project, environment, from_server, to_server, memory_mb, phase, cause, \
             booked_at, changed_at) \
             VALUES ('mov_1', 'team_1', 'shop_move', 'production', 'srv_1', 'bad id', 512, 'booked', 'drain', 3, 3)",
            "DELETE FROM moves",
        ),
    ];
    heard_on_every_thread();
    for (shop, table, breaks, mends) in records {
        run(async move {
            let (stores, ()) = fresh().await;
            for app in [shop, "blog"] {
                placed(&stores, app).await;
            }
            sql(&stores, breaks).await;
            let (handed, said) = traced_through(stores.hand_memory(&wants(shop), &|_| None)).await;
            assert_eq!(handed.unwrap(), Err(NotHanded::Unread), "{table}");
            let said: Vec<_> = said.iter().filter(|event| event.level == "ERROR").collect();
            let [said] = said.as_slice() else { panic!("said once: {said:?}") };
            assert_eq!(said.fields["rows"], format!("{shop} production"));
            assert!(said.fields["error"].contains(&format!("`{table}`")), "{said:?}");
            assert_eq!(stores.placements().await.unwrap().iter().map(|p| p.memory_mb).max(), Some(512));

            assert!(stores.hand_memory(&wants("blog"), &|_| None).await.unwrap().is_ok(), "nobody else's");
            sql(&stores, mends).await;
            let handed = stores.hand_memory(&wants(shop), &|_| None).await.unwrap();
            assert_eq!(handed.map(|handed| handed.memory_mb), Ok(1024), "{table}");
        });
    }
}

#[test]
fn a_database_that_refuses_the_read_is_not_an_app_nobody_can_read() {
    run(async {
        let (stores, ()) = fresh().await;
        placed(&stores, "shop").await;
        sqlx::query("ALTER TABLE placements RENAME TO away").execute(&stores.pool).await.unwrap();
        stores.hand_memory(&wants("shop"), &|_| None).await.unwrap_err();
    });
}
