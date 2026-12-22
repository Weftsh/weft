//! What stays in the certificates' folder, and in memory, as names leave this server and their certificates run out.

use std::path::Path;
use std::sync::Arc;
use std::time::Duration;

use weft_adapter_fakes::{ManualClock, TestCa};
use weft_domain::Timestamp;
use weft_testkit::TempDir;

use crate::Certificates;

const NOW: Timestamp = Timestamp::from_millis(1_797_811_200_000);
const DAY: Duration = Duration::from_secs(24 * 3600);

fn at(time: Timestamp) -> ManualClock {
    ManualClock::at(time.as_millis())
}

fn names(hosts: &[&str]) -> Vec<String> {
    hosts.iter().map(|host| (*host).to_owned()).collect()
}

fn files(dir: &Path) -> Vec<String> {
    let mut files: Vec<String> = std::fs::read_dir(dir)
        .unwrap()
        .map(|entry| entry.unwrap().file_name().to_string_lossy().into_owned())
        .collect();
    files.sort();
    files
}

#[tokio::test]
async fn a_certificate_that_ran_out_goes_once_its_name_is_no_longer_served() {
    let dir = TempDir::new("router-run-out");
    let authority = Arc::new(TestCa::new().unwrap());
    authority.valid_until(NOW.plus(DAY));
    let served = names(&["gone.example.com", "shop.example.com"]);
    let certificates = Certificates::load(dir.path(), Arc::clone(&authority)).asking_for_any_name();
    assert!(certificates.issue_for(&served, None, &at(NOW)).await.is_empty());
    // A custom domain removed, with its certificate in force: it may be back tomorrow.
    let left = names(&["shop.example.com"]);
    authority.valid_until(NOW.plus(DAY * 90));
    certificates.issue_for(&left, None, &at(NOW)).await;
    assert_eq!(files(dir.path()), ["gone.example.com.json", "shop.example.com.json"]);
    assert!(certificates.has("gone.example.com"));

    assert!(certificates.issue_for(&left, None, &at(NOW.plus(DAY))).await.is_empty());
    assert_eq!(files(dir.path()), ["shop.example.com.json"], "its key is gone with it");
    assert!(!certificates.has("gone.example.com"));
    assert!(certificates.has("shop.example.com"));
}

#[tokio::test]
async fn one_that_ran_out_stays_while_its_name_is_served_and_nothing_better_is_had() {
    let dir = TempDir::new("router-run-out");
    let authority = Arc::new(TestCa::new().unwrap());
    authority.valid_until(NOW.plus(DAY));
    let served = names(&["shop.example.com"]);
    let first = Certificates::load(dir.path(), Arc::clone(&authority)).asking_for_any_name();
    first.issue_for(&served, None, &at(NOW)).await;
    // After a restart long after: read back from disk, though it ran out, and kept as the name is served.
    let again = Certificates::load(dir.path(), Arc::clone(&authority));
    assert!(again.forget_run_out(&served, None, NOW.plus(DAY * 30)).is_empty());
    assert_eq!(files(dir.path()), ["shop.example.com.json"]);
    // The previews wildcard is kept while the table offers it, and goes once it does not.
    std::fs::rename(dir.path().join("shop.example.com.json"), dir.path().join("_.preview.test.json"))
        .unwrap();
    let wildcard = Certificates::load(dir.path(), authority);
    wildcard.forget_run_out(&[], Some("*.preview.test"), NOW.plus(DAY * 30));
    assert_eq!(files(dir.path()), ["_.preview.test.json"]);
    wildcard.forget_run_out(&[], None, NOW.plus(DAY * 30));
    assert!(files(dir.path()).is_empty());
}
