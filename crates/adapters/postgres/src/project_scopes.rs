//! The project a free host names, by the project's scope (decision 0195). The scope is worked out from the project's id,
//! so the index `projects_by_scope` (the migration of that name) holds what each scope starts with, and a host anyone may
//! ask about costs one read by that index, never a read of every team's projects.

use weft_domain::{ProjectId, is_project_scope, project_scope};

use crate::connections::Connections;

/// The first eight letters and digits of a project's id after its prefix, exactly as the index has it: Postgres takes the
/// index only for the same expression.
macro_rules! scope_start {
    () => {
        r#"left(lower(regexp_replace(regexp_replace(id, '^prj_', ''), '[^a-zA-Z0-9]', '', 'g') COLLATE "C"), 8)"#
    };
}

/// The id of the project whose scope is `scope`, whatever its team.
///
/// An id of eight letters and digits or more, as every generated one is, has them for its scope. A shorter one's scope
/// goes on with a hash, so what it starts with is some beginning of the scope: each is asked for, and the scope itself
/// settles it.
pub(crate) async fn with_scope(pool: &Connections, scope: &str) -> Result<Option<ProjectId>, sqlx::Error> {
    if !is_project_scope(scope) {
        return Ok(None);
    }
    let starts: Vec<&str> = (0..=scope.len()).filter_map(|end| scope.get(..end)).collect();
    let ids: Vec<String> =
        sqlx::query_scalar(concat!("SELECT id FROM projects WHERE ", scope_start!(), " = ANY($1)"))
            .bind(&starts)
            .fetch_all(pool)
            .await?;
    Ok(ids.iter().filter_map(|id| ProjectId::parse(id).ok()).find(|id| project_scope(id) == scope))
}

#[cfg(test)]
mod tests {
    use weft_domain::ProjectId;
    use weft_ports::ProjectStore;
    use weft_testkit::project_store::project;

    use super::*;
    use crate::tests::{fresh, run};

    #[test]
    fn finds_a_project_by_its_scope_through_the_index() {
        run(async {
            let (stores, ()) = fresh().await;
            let mut asked = stores.pool.pool().acquire().await.unwrap();
            sqlx::query("SET enable_seqscan = off").execute(&mut *asked).await.unwrap();
            let plan: Vec<String> = sqlx::query_scalar(concat!(
                "EXPLAIN SELECT id FROM projects WHERE ",
                scope_start!(),
                " = ANY($1)"
            ))
            .bind(vec!["9k2m4x7q"])
            .fetch_all(&mut *asked)
            .await
            .unwrap();
            assert!(plan.iter().any(|line| line.contains("projects_by_scope")), "{plan:?}");
        });
    }

    /// Every shape an id may have: generated, short, with marks inside it, with no prefix, and of marks alone.
    #[test]
    fn finds_every_project_the_domain_gives_a_scope() {
        run(async {
            let (stores, ()) = fresh().await;
            let ids =
                ["prj_9k2m4x7qp0", "prj_1", "prj_9k2-m4x_6", "shop-of-a-friend", "prj_-", "prj_9k2m4x7r"];
            for (n, id) in ids.iter().enumerate() {
                stores.create(project(id, "team_a", &format!("app{n}"))).await.unwrap();
            }
            for id in ids {
                let id = ProjectId::parse(id).unwrap();
                let found = stores.by_scope(&project_scope(&id)).await.unwrap();
                assert_eq!(found.map(|p| p.id), Some(id));
            }
            for nobodys in ["zzzzzzzz", "", "9k2m4x7", "9K2M4X7Q", "9k2m4x7q0", "é2m4x7q"] {
                assert_eq!(stores.by_scope(nobodys).await.unwrap(), None, "{nobodys}");
            }
        });
    }
}
