use proptest::prelude::*;

use super::*;

fn project(id: &str) -> ProjectId {
    ProjectId::parse(id).unwrap()
}

#[test]
fn keeps_a_blob_under_its_own_project_in_the_blob_area() {
    let path = BlobPath::parse("avatars/ada.png").unwrap();
    let key = path.key(&project("prj_1"));
    assert_eq!(key.as_str(), "blobs/prj_1/avatars/ada.png");
    assert_eq!(ObjectKey::parse(key.as_str()), Ok(key.clone()), "the key is one a store reads back");
    assert_eq!(BlobPath::of(&project("prj_1"), &key), Some(path));
}

#[test]
fn reads_no_path_from_another_projects_key_or_another_area() {
    let key = BlobPath::parse("a.txt").unwrap().key(&project("prj_10"));
    assert_eq!(BlobPath::of(&project("prj_1"), &key), None, "prj_1 is a prefix of prj_10, not its project");
    let cache = ObjectKey::new(BucketArea::Cache, "prj_1/a.txt").unwrap();
    assert_eq!(BlobPath::of(&project("prj_1"), &cache), None);
}

#[test]
fn refuses_a_path_that_could_climb_out_of_its_project() {
    for (text, part) in [
        ("../blog/secrets.txt", ".."),
        ("avatars/../../x", ".."),
        ("/etc/passwd", ""),
        ("avatars//ada.png", ""),
        ("avatars/", ""),
        (".env", ".env"),
        ("a b.txt", "a b.txt"),
        ("avatars\\ada.png", "avatars\\ada.png"),
    ] {
        assert_eq!(BlobPath::parse(text), Err(BlobError::BadPart(part.to_owned())), "{text}");
    }
    assert_eq!(BlobPath::parse(""), Err(BlobError::Empty));
    assert_eq!(BlobPath::parse(&"a".repeat(MOST_PATH_BYTES + 1)), Err(BlobError::TooLong));
    assert!(BlobPath::parse(&"a".repeat(MOST_PATH_BYTES)).is_ok());
}

#[test]
fn says_what_a_bad_path_should_look_like() {
    let said = BlobPath::parse("../x").unwrap_err().to_string();
    assert!(said.contains("is not a part of a blob's path"), "{said}");
}

#[test]
fn lists_under_the_projects_own_prefix_and_refuses_a_prefix_that_is_not_one() {
    assert_eq!(blob_prefix(&project("prj_1"), ""), Ok("blobs/prj_1/".to_owned()));
    assert_eq!(blob_prefix(&project("prj_1"), "avatars/a"), Ok("blobs/prj_1/avatars/a".to_owned()));
    assert_eq!(blob_prefix(&project("prj_1"), "avatars/"), Ok("blobs/prj_1/avatars/".to_owned()));
    for prefix in ["/avatars", "../", "a//b", ".hidden", "a b"] {
        assert_eq!(blob_prefix(&project("prj_1"), prefix), Err(BlobError::BadPrefix), "{prefix}");
    }
}

#[test]
fn a_download_url_lasts_an_hour_unless_asked_for_a_second_to_a_week() {
    assert_eq!(url_lasts(None), Ok(Duration::from_secs(3600)));
    assert_eq!(url_lasts(Some(1)), Ok(Duration::from_secs(1)));
    assert_eq!(url_lasts(Some(604_800)), Ok(MOST_URL_LASTS));
    assert_eq!(url_lasts(Some(0)), Err(BlobError::Lasts));
    assert_eq!(url_lasts(Some(604_801)), Err(BlobError::Lasts));
}

proptest! {
    /// Whatever path is asked for, a key is made only when it lies under the project's own blobs.
    #[test]
    fn no_path_makes_a_key_outside_its_project(text in "[a-z./_=\\- ]{0,40}") {
        if let Ok(path) = BlobPath::parse(&text) {
            let key = path.key(&project("prj_1"));
            prop_assert!(key.as_str().starts_with("blobs/prj_1/"));
            prop_assert!(ObjectKey::parse(key.as_str()).is_ok());
            prop_assert!(!key.segments().any(|segment| segment == ".." || segment.is_empty()));
            prop_assert_eq!(BlobPath::of(&project("prj_1"), &key), Some(path));
        }
    }
}
