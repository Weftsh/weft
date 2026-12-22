//! Uploads on Postgres: the contract, and one upload deployed by many requests at once.

use weft_domain::upload::MOST_HELD;
use weft_domain::{ProjectId, RevisionId, TeamId, Timestamp, Upload, UploadId, UploadPlace};
use weft_ports::UploadStore;

use super::{fresh, run};

weft_testkit::upload_store_contract!(async fresh(), run);

#[test]
fn deploys_at_once_make_one_deployment_of_an_upload() {
    run(async {
        let (stores, ()) = fresh().await;
        let (team, project) = (TeamId::parse("team_a").unwrap(), ProjectId::parse("prj_shop").unwrap());
        let id = UploadId::parse("upl_1").unwrap();
        let made = Timestamp::from_millis(1_796_582_400_000);
        let upload = Upload {
            id: id.clone(),
            team: team.clone(),
            project: project.clone(),
            bytes: 4,
            sha256: "0".repeat(64),
            place: UploadPlace::Bucket,
            arrived: false,
            deployed: None,
            created_at: made,
        };
        stores.create(&upload).await.unwrap();
        // Every task started before any is awaited, so they race (a lazy `map` awaited in turn would not).
        let tasks: Vec<_> = (0..16)
            .map(|n| {
                let (stores, team, project, id) = (stores.clone(), team.clone(), project.clone(), id.clone());
                tokio::spawn(async move {
                    let revision = RevisionId::parse(&format!("rev_{n}")).unwrap();
                    stores.deploy(&team, &id, &project, &revision, made).await
                })
            })
            .collect();
        let mut made_from = Vec::new();
        for task in tasks {
            if let Some(deployed) = task.await.unwrap().unwrap() {
                made_from.extend(deployed.deployed);
            }
        }
        assert_eq!(made_from.len(), 1, "of 16 deploys at once, exactly one is made from the upload");
        let kept = stores.get(&team, &id).await.unwrap().unwrap();
        assert_eq!(kept.deployed.as_ref(), made_from.first(), "the one made is the one the upload names");
    });
}

#[test]
fn uploads_made_at_once_never_pass_the_teams_share_together() {
    run(async {
        let (stores, ()) = fresh().await;
        let tasks: Vec<_> = (0..MOST_HELD * 2)
            .map(|n| {
                let stores = stores.clone();
                tokio::spawn(async move {
                    let upload = Upload {
                        id: UploadId::parse(&format!("upl_{n}")).unwrap(),
                        team: TeamId::parse("team_a").unwrap(),
                        project: ProjectId::parse("prj_shop").unwrap(),
                        bytes: 4,
                        sha256: "0".repeat(64),
                        place: UploadPlace::ControlPlane,
                        arrived: false,
                        deployed: None,
                        created_at: Timestamp::from_millis(1_796_582_400_000),
                    };
                    stores.create(&upload).await.unwrap()
                })
            })
            .collect();
        let mut kept = 0;
        for task in tasks {
            kept += u32::from(task.await.unwrap());
        }
        assert_eq!(kept, MOST_HELD);
    });
}
