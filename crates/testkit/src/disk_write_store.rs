//! The `DiskWriteStore` contract: `weft_testkit::disk_write_store_contract!((store, guard))`.

use weft_domain::{DiskWrites, OneLine, ProjectId};
use weft_ports::DiskWriteStore;

fn project(id: &str) -> ProjectId {
    ProjectId::parse(id).unwrap()
}

/// 5 December 2026, in milliseconds.
const NOW: u64 = 1_796_496_000_000;

/// `files` files of `bytes` each, in `place`.
fn wrote(files: u64, bytes: u64, place: &str) -> DiskWrites {
    let mut writes = DiskWrites::default();
    for n in 0..files {
        let name = format!("f{n}");
        writes.count(&[place, &name], bytes);
    }
    writes
}

pub async fn keeps_a_measure_and_reads_it_back(store: &impl DiskWriteStore) {
    let shop = project("prj_shop");
    store.record(&shop, "srv_a", vec![("rev_1".to_owned(), wrote(2, 10, "uploads"))], NOW).await.unwrap();
    let read = store.read(&shop, NOW).await.unwrap();
    assert_eq!(read.len(), 1);
    assert_eq!(read["rev_1"], wrote(2, 10, "uploads"));
}

pub async fn keeps_the_last_a_server_said_of_a_revision(store: &impl DiskWriteStore) {
    let shop = project("prj_shop");
    store.record(&shop, "srv_a", vec![("rev_1".to_owned(), wrote(1, 10, "data"))], NOW).await.unwrap();
    store.record(&shop, "srv_a", vec![("rev_1".to_owned(), wrote(3, 10, "uploads"))], NOW + 1).await.unwrap();
    assert_eq!(store.read(&shop, NOW).await.unwrap()["rev_1"], wrote(3, 10, "uploads"));
}

pub async fn forgets_a_revision_a_server_measured_with_nothing_written(store: &impl DiskWriteStore) {
    let shop = project("prj_shop");
    store.record(&shop, "srv_a", vec![("rev_1".to_owned(), wrote(1, 10, "data"))], NOW).await.unwrap();
    store.record(&shop, "srv_a", vec![("rev_1".to_owned(), DiskWrites::default())], NOW + 1).await.unwrap();
    assert!(store.read(&shop, 0).await.unwrap().is_empty());
}

pub async fn keeps_what_a_server_said_of_revisions_it_does_not_name(store: &impl DiskWriteStore) {
    let shop = project("prj_shop");
    store.record(&shop, "srv_a", vec![("rev_1".to_owned(), wrote(1, 10, "data"))], NOW).await.unwrap();
    store.record(&shop, "srv_a", vec![("rev_2".to_owned(), wrote(2, 5, "uploads"))], NOW).await.unwrap();
    let read = store.read(&shop, NOW).await.unwrap();
    assert_eq!(read.keys().map(String::as_str).collect::<Vec<_>>(), ["rev_1", "rev_2"]);
}

pub async fn merges_the_servers_measures_of_a_revision(store: &impl DiskWriteStore) {
    let shop = project("prj_shop");
    store.record(&shop, "srv_a", vec![("rev_1".to_owned(), wrote(1, 10, "data"))], NOW).await.unwrap();
    store.record(&shop, "srv_b", vec![("rev_1".to_owned(), wrote(2, 5, "uploads"))], NOW).await.unwrap();
    let read = store.read(&shop, NOW).await.unwrap();
    assert_eq!(read["rev_1"], wrote(1, 10, "data").merged(wrote(2, 5, "uploads")));
    assert_eq!(read["rev_1"].places, ["data/", "uploads/"]);
}

pub async fn reads_only_the_measures_sent_since(store: &impl DiskWriteStore) {
    let shop = project("prj_shop");
    store.record(&shop, "srv_old", vec![("rev_1".to_owned(), wrote(1, 10, "data"))], NOW - 1).await.unwrap();
    store.record(&shop, "srv_new", vec![("rev_1".to_owned(), wrote(2, 5, "uploads"))], NOW).await.unwrap();
    store.record(&shop, "srv_old", vec![("rev_2".to_owned(), wrote(1, 1, "tmp2"))], NOW - 1).await.unwrap();
    let read = store.read(&shop, NOW).await.unwrap();
    assert_eq!(read.len(), 1, "rev_2 was measured only before");
    assert_eq!(read["rev_1"], wrote(2, 5, "uploads"));
}

pub async fn keeps_projects_apart(store: &impl DiskWriteStore) {
    let (shop, blog) = (project("prj_shop"), project("prj_blog"));
    store.record(&shop, "srv_a", vec![("rev_1".to_owned(), wrote(1, 10, "data"))], NOW).await.unwrap();
    assert!(store.read(&blog, 0).await.unwrap().is_empty());
}

/// One measure of `record_all`.
fn of(project: &ProjectId, revision: &str, writes: DiskWrites) -> (ProjectId, String, DiskWrites) {
    (project.clone(), revision.to_owned(), writes)
}

pub async fn keeps_many_projects_measures_at_once(store: &impl DiskWriteStore) {
    let (shop, blog, docs) = (project("prj_shop"), project("prj_blog"), project("prj_docs"));
    let before = vec![
        of(&shop, "rev_1", wrote(1, 10, "data")),
        of(&shop, "rev_2", wrote(2, 10, "data")),
        of(&blog, "rev_1", wrote(3, 10, "data")),
        of(&docs, "rev_9", wrote(4, 10, "data")),
    ];
    store.record_all("srv_a", before, NOW).await.unwrap();
    store.record_all("srv_b", vec![of(&shop, "rev_1", wrote(5, 10, "data"))], NOW).await.unwrap();
    let report = vec![
        of(&shop, "rev_1", DiskWrites::default()),
        of(&blog, "rev_1", wrote(6, 5, "uploads")),
        of(&docs, "rev_1", wrote(7, 5, "uploads")),
    ];
    store.record_all("srv_a", report, NOW + 1).await.unwrap();
    let kept = |of: &[(&str, DiskWrites)]| of.iter().map(|(id, w)| ((*id).to_owned(), w.clone())).collect();
    let shops = kept(&[("rev_1", wrote(5, 10, "data")), ("rev_2", wrote(2, 10, "data"))]);
    assert_eq!(store.read(&shop, NOW).await.unwrap(), shops, "only srv_a's word on rev_1 is forgotten");
    assert_eq!(store.read(&blog, NOW).await.unwrap(), kept(&[("rev_1", wrote(6, 5, "uploads"))]));
    let docs_kept = kept(&[("rev_1", wrote(7, 5, "uploads")), ("rev_9", wrote(4, 10, "data"))]);
    assert_eq!(store.read(&docs, NOW).await.unwrap(), docs_kept);
}

pub async fn keeps_a_measure_for_each_project_a_revision_is_named_under(store: &impl DiskWriteStore) {
    let (shop, blog) = (project("prj_shop"), project("prj_blog"));
    let report = vec![of(&shop, "rev_1", wrote(1, 10, "data")), of(&blog, "rev_1", wrote(2, 5, "uploads"))];
    store.record_all("srv_a", report, NOW).await.unwrap();
    assert_eq!(store.read(&shop, NOW).await.unwrap()["rev_1"], wrote(1, 10, "data"));
    assert_eq!(store.read(&blog, NOW).await.unwrap()["rev_1"], wrote(2, 5, "uploads"));
}

pub async fn keeps_the_last_measure_of_a_revision_named_twice_at_once(store: &impl DiskWriteStore) {
    let shop = project("prj_shop");
    let report = vec![
        of(&shop, "rev_1", wrote(1, 10, "data")),
        of(&shop, "rev_2", wrote(1, 10, "data")),
        of(&shop, "rev_1", wrote(2, 5, "uploads")),
        of(&shop, "rev_2", DiskWrites::default()),
    ];
    store.record_all("srv_a", report, NOW).await.unwrap();
    let read = store.read(&shop, NOW).await.unwrap();
    assert_eq!(read.into_iter().collect::<Vec<_>>(), [("rev_1".to_owned(), wrote(2, 5, "uploads"))]);
}

/// A folder's name is whatever the app gave it, as the wire reads it.
pub async fn takes_text_whatever_a_program_put_in_it(store: &impl DiskWriteStore) {
    let shop = project("prj_shop");
    let writes = wrote(1, 10, &OneLine::<512>::from(crate::HOSTILE));
    store.record(&shop, "srv_a", vec![("rev_1".to_owned(), writes.clone())], NOW).await.unwrap();
    assert_eq!(store.read(&shop, NOW).await.unwrap()["rev_1"], writes);
}

#[macro_export]
macro_rules! disk_write_store_contract {
    (async $make:expr, $run:path) => {
        mod disk_write_store_contract {
            #[allow(unused_imports)]
            use super::*;
            $crate::__contract_cases!(disk_write_store; async $make, $run;
                keeps_a_measure_and_reads_it_back, keeps_the_last_a_server_said_of_a_revision,
                forgets_a_revision_a_server_measured_with_nothing_written,
                keeps_what_a_server_said_of_revisions_it_does_not_name, merges_the_servers_measures_of_a_revision,
                reads_only_the_measures_sent_since, takes_text_whatever_a_program_put_in_it, keeps_projects_apart,
                keeps_many_projects_measures_at_once, keeps_a_measure_for_each_project_a_revision_is_named_under,
                keeps_the_last_measure_of_a_revision_named_twice_at_once);
        }
    };
    ($make:expr) => {
        mod disk_write_store_contract {
            #[allow(unused_imports)]
            use super::*;
            $crate::__contract_cases!(disk_write_store; sync $make;
                keeps_a_measure_and_reads_it_back, keeps_the_last_a_server_said_of_a_revision,
                forgets_a_revision_a_server_measured_with_nothing_written,
                keeps_what_a_server_said_of_revisions_it_does_not_name, merges_the_servers_measures_of_a_revision,
                reads_only_the_measures_sent_since, takes_text_whatever_a_program_put_in_it, keeps_projects_apart,
                keeps_many_projects_measures_at_once, keeps_a_measure_for_each_project_a_revision_is_named_under,
                keeps_the_last_measure_of_a_revision_named_twice_at_once);
        }
    };
}
