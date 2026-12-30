use std::os::unix::fs::{PermissionsExt, symlink};

use weft_testkit::TempDir;

use super::*;

fn folder(data: &TempDir, id: &str) -> ServiceFolder {
    ServiceFolder::of(data.path(), id).unwrap()
}

fn mode(path: &Path) -> u32 {
    std::fs::metadata(path).unwrap().permissions().mode() & 0o777
}

#[test]
fn makes_the_folders_for_data_and_dumps_once_for_the_agents_user_alone() {
    let data = TempDir::new("service-folders");
    let service = folder(&data, "svc_1");
    service.make().unwrap();
    assert_eq!(service.data(), data.path().join("services/svc_1/data"));
    assert_eq!((mode(&service.data()), mode(&service.dumps())), (0o700, 0o700));

    std::fs::write(service.data().join("PG_VERSION"), "16").unwrap();
    std::fs::set_permissions(service.data(), std::fs::Permissions::from_mode(0o750)).unwrap();
    service.make().unwrap();
    assert_eq!(std::fs::read_to_string(service.data().join("PG_VERSION")).unwrap(), "16");
    assert_eq!(mode(&service.data()), 0o750, "what is there is left as it is");
}

#[test]
fn takes_no_link_or_file_for_a_services_data() {
    let data = TempDir::new("service-folders-link");
    let service = folder(&data, "svc_1");
    std::fs::create_dir_all(service.path()).unwrap();
    symlink(data.path(), service.data()).unwrap();
    assert!(service.make().is_err());
    std::fs::remove_file(service.data()).unwrap();
    std::fs::write(service.data(), "a file").unwrap();
    assert!(service.make().is_err());
}

#[test]
fn removes_the_whole_folder_of_one_service_and_nothing_else() {
    let data = TempDir::new("service-folders-remove");
    let (gone, stays) = (folder(&data, "svc_1"), folder(&data, "svc_10"));
    for service in [&gone, &stays] {
        service.make().unwrap();
        std::fs::write(service.data().join("table"), "rows").unwrap();
    }
    // What a link in the data leads to is another's.
    symlink(stays.data(), gone.data().join("tablespace")).unwrap();
    std::fs::set_permissions(gone.dumps(), std::fs::Permissions::from_mode(0o500)).unwrap();

    gone.remove().unwrap();
    assert!(!gone.path().exists());
    assert_eq!(std::fs::read_to_string(stays.data().join("table")).unwrap(), "rows");
}

#[test]
fn removing_a_service_that_is_not_there_is_done_already() {
    let data = TempDir::new("service-folders-none");
    let service = folder(&data, "svc_1");
    assert_eq!(service.remove(), Ok(()), "with no folder for services at all");
    service.make().unwrap();
    service.remove().unwrap();
    assert_eq!(service.remove(), Ok(()));
}

/// Where the folder for services is no folder, it cannot tell that the service's is gone.
#[test]
fn does_not_say_removed_when_it_could_not_remove() {
    let data = TempDir::new("service-folders-stuck");
    let elsewhere = TempDir::new("service-folders-elsewhere");
    std::fs::create_dir_all(elsewhere.path().join("svc_1/data")).unwrap();
    symlink(elsewhere.path(), data.path().join("services")).unwrap();
    let said = folder(&data, "svc_1").remove().unwrap_err();
    assert!(said.starts_with("cannot remove the service's folder: "), "{said}");
    assert!(elsewhere.path().join("svc_1/data").is_dir());
}

#[test]
fn an_id_that_is_no_services_id_names_no_folder() {
    let data = TempDir::new("service-folders-ids");
    for id in ["", ".", "..", "/", "../builds", "svc_1/data", "/etc", "svc 1", "SVC_1", "svc_1\0", "svc_1\n"]
    {
        assert!(ServiceFolder::of(data.path(), id).is_err(), "{id:?}");
    }
    assert!(ServiceFolder::of(data.path(), &"a".repeat(65)).is_err());
}

#[test]
fn a_given_up_that_cannot_be_read_is_known_only_of_one_that_has_listened() {
    let data = TempDir::new("service-folders-unread");
    let service = folder(&data, "svc_1");
    assert_eq!((service.given_up(), service.known()), (Ok(None), Ok(ServiceKnown::NeverListened)));
    std::fs::create_dir_all(service.path().join(GIVEN_UP)).unwrap();
    let why = service.given_up().unwrap_err();
    assert!(why.starts_with("cannot read whether the service was given up: "), "{why}");
    assert_eq!(service.known(), Err(why));
    service.note_listened().unwrap();
    assert_eq!(service.known(), Ok(ServiceKnown::Listened));
}
