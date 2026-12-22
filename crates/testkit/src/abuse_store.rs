//! The `AbuseStore` contract: `weft_testkit::abuse_store_contract!((store, guard))`, or `(async make(), run)`.
//! That a restore made while the check reads is never undone is `Takedown.tla`'s; here, one step after another.

use weft_domain::abuse::{
    NewReport, ReportReason, ReportState, ReportedAddress, Reporter, Said, Takedown, TakenDownBy,
};
use weft_domain::{ProjectId, TeamId, Timestamp};
use weft_ports::AbuseStore;

fn project(id: &str) -> ProjectId {
    ProjectId::parse(id).unwrap()
}

fn at(seconds: u64) -> Timestamp {
    Timestamp::from_millis(1_800_000_000_000 + seconds * 1_000)
}

fn report(of: &str, reason: ReportReason, url: &str, details: &str) -> NewReport {
    let host = url.trim_start_matches("https://").split('/').next().unwrap().to_owned();
    NewReport {
        address: ReportedAddress { url: url.to_owned(), host },
        project: project(of),
        team: TeamId::parse("team_acme").unwrap(),
        reason,
        details: details.to_owned(),
        contact: Some("seen@example.com".to_owned()),
        by: Reporter::Someone,
    }
}

fn takedown(of: &str, by: TakenDownBy, reason: &str, seconds: u64) -> Takedown {
    Takedown { project: project(of), by, reason: reason.to_owned(), at: at(seconds) }
}

async fn open_ids(store: &impl AbuseStore) -> Vec<String> {
    store.open_reports().await.unwrap().into_iter().map(|r| r.id).collect()
}

pub async fn keeps_a_report_as_it_was_made_and_lists_it_open(store: &impl AbuseStore) {
    let made = report("prj_shop", ReportReason::Phishing, "https://shop.weft.test/login", "My bank's page");
    let kept = store.report(made.clone(), "abr_1", at(10)).await.unwrap();
    assert_eq!(
        (kept.id.as_str(), kept.times, kept.first_at, kept.last_at, kept.state),
        ("abr_1", 1, at(10), at(10), ReportState::Open)
    );
    assert_eq!((&kept.address, &kept.project, &kept.team), (&made.address, &made.project, &made.team));
    assert_eq!(
        (kept.reason, kept.details.as_str(), kept.by),
        (ReportReason::Phishing, "My bank's page", Reporter::Someone)
    );
    assert_eq!(kept.contact.as_deref(), Some("seen@example.com"));
    assert_eq!(store.open_reports().await.unwrap(), vec![kept]);
}

pub async fn counts_reports_of_one_project_for_one_reason_as_one(store: &impl AbuseStore) {
    let first = report("prj_shop", ReportReason::Phishing, "https://shop.weft.test/login", "My bank's page");
    store.report(first, "abr_1", at(10)).await.unwrap();
    let again = report("prj_shop", ReportReason::Phishing, "https://main--shop.preview.test/", "Again");
    let counted = store.report(again, "abr_2", at(20)).await.unwrap();
    assert_eq!(
        (counted.id.as_str(), counted.times, counted.first_at, counted.last_at),
        ("abr_1", 2, at(10), at(20))
    );
    assert_eq!(counted.address.url, "https://shop.weft.test/login", "the first report's address stays");
    assert_eq!(counted.details, "My bank's page");
    let spam = report("prj_shop", ReportReason::Spam, "https://shop.weft.test/", "Ads");
    assert_eq!(store.report(spam, "abr_3", at(30)).await.unwrap().times, 1);
    let other = report("prj_blog", ReportReason::Phishing, "https://blog.weft.test/", "Another");
    assert_eq!(store.report(other, "abr_4", at(25)).await.unwrap().times, 1);
    assert_eq!(open_ids(store).await, ["abr_3", "abr_4", "abr_1"], "the most recently made first");
}

/// An app's owner may be the first to report it, in words that say nothing: what others write later is kept too.
pub async fn keeps_what_later_reporters_say_beside_the_first(store: &impl AbuseStore) {
    let url = "https://shop.weft.test/login";
    let bland =
        NewReport { contact: None, ..report("prj_shop", ReportReason::Phishing, url, "testing the form") };
    assert!(store.report(bland.clone(), "abr_1", at(10)).await.unwrap().latest.is_empty());
    let victim = "It asked for my card, and 200 euros are gone";
    let said = report("prj_shop", ReportReason::Phishing, "https://shop.weft.test/pay", victim);
    store.report(said, "abr_2", at(20)).await.unwrap();
    store.report(bland, "abr_3", at(30)).await.unwrap();
    let open = store.open_reports().await.unwrap();
    assert_eq!((open.len(), open[0].times, open[0].details.as_str()), (1, 3, "testing the form"));
    let kept = Said {
        url: "https://shop.weft.test/pay".to_owned(),
        details: victim.to_owned(),
        contact: Some("seen@example.com".to_owned()),
        at: at(20),
    };
    assert_eq!(open[0].latest, [kept]);
}

pub async fn dismisses_an_open_report_and_counts_the_next_one_afresh(store: &impl AbuseStore) {
    let made = report("prj_shop", ReportReason::Spam, "https://shop.weft.test/", "Ads");
    store.report(made.clone(), "abr_1", at(10)).await.unwrap();
    assert!(store.dismiss("abr_1").await.unwrap());
    assert!(open_ids(store).await.is_empty());
    assert!(!store.dismiss("abr_1").await.unwrap(), "a closed report is not dismissed again");
    assert!(!store.dismiss("abr_none").await.unwrap());
    let next = store.report(made, "abr_2", at(20)).await.unwrap();
    assert_eq!((next.id.as_str(), next.times), ("abr_2", 1));
}

pub async fn an_operator_takedown_closes_the_projects_open_reports(store: &impl AbuseStore) {
    let shop = report("prj_shop", ReportReason::Phishing, "https://shop.weft.test/", "My bank's page");
    store.report(shop, "abr_1", at(10)).await.unwrap();
    let blog = report("prj_blog", ReportReason::Phishing, "https://blog.weft.test/", "Another");
    store.report(blog, "abr_2", at(11)).await.unwrap();
    let down = takedown("prj_shop", TakenDownBy::Operator, "Phishing for a bank's customers", 20);
    store.take_down(&down).await.unwrap();
    assert_eq!(open_ids(store).await, ["abr_2"]);
    assert_eq!(store.takedown_of(&project("prj_shop")).await.unwrap(), Some(down.clone()));
    assert_eq!(store.takedown_of(&project("prj_blog")).await.unwrap(), None);
    assert_eq!(store.taken_down().await.unwrap(), vec![down]);
    let again = takedown("prj_shop", TakenDownBy::Operator, "Phishing, and malware too", 30);
    store.take_down(&again).await.unwrap();
    assert_eq!(store.taken_down().await.unwrap(), vec![again], "taken down again: the latest reason");
}

pub async fn lists_the_projects_taken_down_most_recent_first(store: &impl AbuseStore) {
    let shop = takedown("prj_shop", TakenDownBy::Operator, "Phishing", 10);
    let blog = takedown("prj_blog", TakenDownBy::Check, "Listed", 20);
    store.take_down(&shop).await.unwrap();
    assert!(store.take_down_unless_cleared(&blog).await.unwrap());
    assert_eq!(store.taken_down().await.unwrap(), vec![blog.clone(), shop.clone()]);
    let asked = [project("prj_shop"), project("prj_up")];
    assert_eq!(store.taken_down_of(&asked).await.unwrap(), vec![shop], "of those asked about alone");
    assert_eq!(store.taken_down_of(&[]).await.unwrap(), vec![]);
}

pub async fn restores_only_a_project_that_is_down(store: &impl AbuseStore) {
    let shop = project("prj_shop");
    assert!(!store.restore(&shop).await.unwrap());
    store.take_down(&takedown("prj_shop", TakenDownBy::Operator, "Phishing", 10)).await.unwrap();
    assert!(store.restore(&shop).await.unwrap());
    assert_eq!(store.takedown_of(&shop).await.unwrap(), None);
    assert!(store.taken_down().await.unwrap().is_empty());
    assert!(!store.restore(&shop).await.unwrap());
}

pub async fn the_check_takes_down_only_a_project_up_and_never_restored(store: &impl AbuseStore) {
    let made = report("prj_shop", ReportReason::Phishing, "https://shop.weft.test/", "My bank's page");
    store.report(made, "abr_1", at(5)).await.unwrap();
    let listed = takedown("prj_shop", TakenDownBy::Check, "Google's Web Risk lists it", 10);
    assert!(store.take_down_unless_cleared(&listed).await.unwrap());
    assert!(open_ids(store).await.is_empty(), "it closes the project's reports");
    assert_eq!(store.takedown_of(&project("prj_shop")).await.unwrap(), Some(listed.clone()));
    let later = takedown("prj_shop", TakenDownBy::Check, "Listed again", 20);
    assert!(!store.take_down_unless_cleared(&later).await.unwrap(), "already down");
    assert_eq!(store.takedown_of(&project("prj_shop")).await.unwrap(), Some(listed));
    assert!(store.restore(&project("prj_shop")).await.unwrap());
    assert!(!store.take_down_unless_cleared(&later).await.unwrap(), "the operator looked and put it back");
    assert_eq!(store.takedown_of(&project("prj_shop")).await.unwrap(), None);
}

pub async fn only_the_operator_takes_down_again_what_they_restored(store: &impl AbuseStore) {
    let shop = project("prj_shop");
    store.take_down(&takedown("prj_shop", TakenDownBy::Operator, "Phishing", 10)).await.unwrap();
    store.restore(&shop).await.unwrap();
    let again = takedown("prj_shop", TakenDownBy::Operator, "Phishing again", 20);
    store.take_down(&again).await.unwrap();
    assert_eq!(store.takedown_of(&shop).await.unwrap(), Some(again));
    store.restore(&shop).await.unwrap();
    let listed = takedown("prj_shop", TakenDownBy::Check, "Listed", 30);
    assert!(!store.take_down_unless_cleared(&listed).await.unwrap(), "still the operator's");
}

#[macro_export]
macro_rules! abuse_store_contract {
    (async $make:expr, $run:path) => {
        mod abuse_store_contract {
            #[allow(unused_imports)]
            use super::*;
            $crate::__contract_cases!(abuse_store; async $make, $run;
                keeps_a_report_as_it_was_made_and_lists_it_open,
                counts_reports_of_one_project_for_one_reason_as_one,
                keeps_what_later_reporters_say_beside_the_first,
                dismisses_an_open_report_and_counts_the_next_one_afresh,
                an_operator_takedown_closes_the_projects_open_reports,
                lists_the_projects_taken_down_most_recent_first,
                restores_only_a_project_that_is_down,
                the_check_takes_down_only_a_project_up_and_never_restored,
                only_the_operator_takes_down_again_what_they_restored);
        }
    };
    ($make:expr) => {
        mod abuse_store_contract {
            #[allow(unused_imports)]
            use super::*;
            $crate::__contract_cases!(abuse_store; sync $make;
                keeps_a_report_as_it_was_made_and_lists_it_open,
                counts_reports_of_one_project_for_one_reason_as_one,
                keeps_what_later_reporters_say_beside_the_first,
                dismisses_an_open_report_and_counts_the_next_one_afresh,
                an_operator_takedown_closes_the_projects_open_reports,
                lists_the_projects_taken_down_most_recent_first,
                restores_only_a_project_that_is_down,
                the_check_takes_down_only_a_project_up_and_never_restored,
                only_the_operator_takes_down_again_what_they_restored);
        }
    };
}
