use super::*;

const DIGEST: &str = "9f86d081884c7d659a2feaa0c55ad015a3bf4f1b2b0b822cd15d6c15b0f00a08";

fn upload(place: UploadPlace) -> Upload {
    Upload {
        id: UploadId::parse("upl_1").unwrap(),
        team: TeamId::first(),
        project: ProjectId::parse("prj_1").unwrap(),
        bytes: 2_048,
        sha256: DIGEST.to_owned(),
        place,
        arrived: false,
        deployed: None,
        created_at: Timestamp::from_millis(0),
    }
}

#[test]
fn an_archive_is_some_bytes_up_to_its_limit_with_a_sha256() {
    assert_eq!(Upload::check(2_048, DIGEST), Ok(()));
    assert_eq!(Upload::check(MOST_PACKED, DIGEST), Ok(()));
    assert_eq!(Upload::check(MOST_PACKED + 1, DIGEST), Err(UploadRefused::TooLarge(MOST_PACKED + 1)));
    assert_eq!(Upload::check(0, DIGEST), Err(UploadRefused::Empty));
    for bad in ["", "abc", &DIGEST.to_uppercase(), &format!("{}g", &DIGEST[1..])] {
        assert_eq!(Upload::check(2_048, bad), Err(UploadRefused::Digest), "{bad}");
    }
}

#[test]
fn keeps_it_in_the_bucket_under_its_project() {
    assert_eq!(upload(UploadPlace::Bucket).key().as_str(), "uploads/prj_1/upl_1.tar.gz");
    assert_eq!(ObjectKey::parse("uploads/prj_1/upl_1.tar.gz"), Ok(upload(UploadPlace::Bucket).key()));
}

#[test]
fn only_its_own_project_deploys_it_once_and_whole() {
    let mine = ProjectId::parse("prj_1").unwrap();
    assert_eq!(
        upload(UploadPlace::Bucket).deployable_by(&mine),
        Ok(()),
        "a bucket's is checked as it is deployed"
    );
    let other = ProjectId::parse("prj_2").unwrap();
    assert_eq!(
        upload(UploadPlace::Bucket).deployable_by(&other),
        Err(UploadRefused::NotFound("upl_1".to_owned()))
    );
    let held = upload(UploadPlace::ControlPlane);
    assert_eq!(held.deployable_by(&mine), Err(UploadRefused::NotArrived("upl_1".to_owned())));
    let arrived = Upload { arrived: true, ..held };
    assert_eq!(arrived.deployable_by(&mine), Ok(()));
    let deployed = Upload { deployed: Some(RevisionId::parse("rev_1").unwrap()), ..arrived };
    assert_eq!(
        deployed.deployable_by(&mine),
        Err(UploadRefused::Deployed("upl_1".to_owned(), "rev_1".to_owned()))
    );
}

#[test]
fn goes_an_hour_after_it_was_made_unless_deployed_then_a_day() {
    let hour = Timestamp::from_millis(60 * 60 * 1000);
    let undeployed = upload(UploadPlace::ControlPlane);
    assert!(!undeployed.stale(Timestamp::from_millis(hour.as_millis() - 1)));
    assert!(undeployed.stale(hour));
    let deployed = Upload { deployed: Some(RevisionId::parse("rev_1").unwrap()), ..undeployed };
    assert!(!deployed.stale(hour), "its build may still be waiting for a server");
    assert!(deployed.stale(Timestamp::from_millis(24 * hour.as_millis())));
}

#[test]
fn names_where_it_is_kept() {
    for place in [UploadPlace::Bucket, UploadPlace::ControlPlane] {
        assert_eq!(UploadPlace::parse(place.name()), Some(place));
    }
    assert_eq!(UploadPlace::parse("disk"), None);
}

#[test]
fn is_deployed_within_fifty_minutes_well_before_the_sweep_takes_it() {
    let made = upload(UploadPlace::Bucket);
    let at = |minutes: u64| Timestamp::from_millis(minutes * 60_000);
    assert_eq!(made.deployable_at(at(49)), Ok(()));
    assert_eq!(made.deployable_at(at(50)), Err(UploadRefused::Expired("upl_1".to_owned())));
    assert!(!made.stale(at(50)), "the sweep leaves it ten minutes more");
    let since = Upload::made_since(at(50));
    assert!(made.created_at < since, "a deploy's compare-and-set refuses it at 50 minutes too");
    assert_eq!(Upload::made_since(at(49)), Timestamp::from_millis(1), "and takes it a minute before");
}
