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

#[test]
fn the_control_plane_keeps_twenty_folders_of_one_team_and_500_mb_of_them() {
    let held = |bytes: u64, arrived: bool, at: u64| Upload {
        bytes,
        arrived,
        created_at: Timestamp::from_millis(at),
        ..upload(UploadPlace::ControlPlane)
    };
    let now = u64::try_from(SEND_WITHIN.as_millis()).unwrap();
    let new = |bytes: u64| held(bytes, false, now);
    let small = vec![held(1, true, 0); 19];
    assert!(new(1).fits_beside(&small), "the twentieth");
    let twenty = vec![held(1, true, 0); 20];
    assert!(!new(1).fits_beside(&twenty), "however small, twenty are as many as it keeps");
    let large = vec![held(MOST_PACKED, false, now); 4];
    assert!(new(MOST_PACKED).fits_beside(&large), "500 MB of them");
    assert!(!new(MOST_PACKED).fits_beside(large.iter().chain(&small[..1])), "and not a byte more");
    let never_sent = vec![held(MOST_PACKED, false, 0); 30];
    assert!(new(1).fits_beside(&never_sent), "one that can no longer be sent takes nothing");
    let in_the_bucket = Upload { created_at: Timestamp::from_millis(now), ..upload(UploadPlace::Bucket) };
    assert!(
        new(1).fits_beside(&vec![in_the_bucket.clone(); 30]),
        "one in the team's bucket takes nothing here"
    );
    assert!(in_the_bucket.fits_beside(&twenty), "and is never refused for those here");
    assert!(UploadRefused::TooManyHeld.to_string().contains("20 folders of a team at once, and 500 MB"));
    assert_eq!(MOST_HELD_BYTES / (1024 * 1024), 500);
}
