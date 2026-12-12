//! Production's app key on Postgres, rotated and given from many connections at once (decision 0187).

use weft_domain::{ProjectId, RevisionId, Timestamp};
use weft_ports::AppKeyStore;

use super::{fresh, run};

/// Sixteen rotations asked at once each move the generation on once: none is lost to another.
#[test]
fn counts_every_rotation_of_many_asked_at_once() {
    run(async {
        let (stores, ()) = fresh().await;
        let project = ProjectId::parse("prj_shop").unwrap();
        // Every task started before any is awaited, so they race (a lazy `map` awaited in turn would not).
        let tasks: Vec<_> = (0..16u64)
            .map(|n| {
                let (stores, project) = (stores.clone(), project.clone());
                tokio::spawn(async move {
                    let by = format!("person {n}");
                    stores.rotate(&project, &by, Timestamp::from_millis(10 + n)).await.unwrap().generation
                })
            })
            .collect();
        let mut seen = Vec::new();
        for task in tasks {
            seen.push(task.await.unwrap());
        }
        seen.sort_unstable();
        assert_eq!(seen, (1..=16).collect::<Vec<u32>>(), "each rotation read back a generation of its own");
        assert_eq!(stores.production(&project).await.unwrap().generation, 16);
    });
}

/// Builds of one revision on many servers at once, each having read a different generation, are all given the one
/// kept: no copy holds a key another copy's jobs would be refused with.
#[test]
fn gives_every_build_of_a_revision_one_generation_however_many_ask_at_once() {
    run(async {
        let (stores, ()) = fresh().await;
        let (project, revision) =
            (ProjectId::parse("prj_shop").unwrap(), RevisionId::parse("rev_1").unwrap());
        let tasks: Vec<_> = (0..16u32)
            .map(|read| {
                let (stores, project, revision) = (stores.clone(), project.clone(), revision.clone());
                tokio::spawn(async move { stores.give(&project, &revision, read).await.unwrap() })
            })
            .collect();
        let mut given = Vec::new();
        for task in tasks {
            given.push(task.await.unwrap());
        }
        let kept = stores.given(&project, &revision).await.unwrap().expect("one kept");
        assert!(given.iter().all(|one| *one == kept), "every build was given {kept}: {given:?}");
    });
}
