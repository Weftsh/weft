use weft_testkit::url_reputation::{CANNED_KEY, serve_canned_listings};

use super::*;

fn run<F: std::future::Future>(future: F) -> F::Output {
    tokio::runtime::Builder::new_multi_thread().enable_all().build().unwrap().block_on(future)
}

async fn canned() -> (WebRisk, ()) {
    (WebRisk::at(&serve_canned_listings(), CANNED_KEY, &Trust::default()), ())
}

weft_testkit::url_reputation_contract!(async canned(), run);

#[test]
fn says_a_key_google_does_not_know_is_refused_without_repeating_it() {
    run(async {
        let key = "a-key-nobody-gave";
        let refused = WebRisk::at(&serve_canned_listings(), key, &Trust::default())
            .listed("https://phish.weft.test/")
            .await;
        let Err(ReputationError::Refused(why)) = refused else { panic!("{refused:?}") };
        assert_eq!(why, "API key not valid.");
        assert!(!why.contains(key));
    });
}

#[test]
fn never_shows_the_key() {
    let risk = WebRisk::new("the-operators-own-key", &Trust::default());
    let shown = format!("{risk:?}");
    assert!(!shown.contains("the-operators-own-key"), "{shown}");
    assert!(shown.contains("webrisk.googleapis.com"));
}

#[test]
fn says_web_risk_is_unavailable_where_nothing_answers() {
    run(async {
        let answer = WebRisk::at("http://127.0.0.1:9", "the-operators-own-key", &Trust::default())
            .listed("https://shop.weft.test/")
            .await;
        let Err(ReputationError::Unavailable(why)) = answer else { panic!("{answer:?}") };
        assert!(!why.contains("the-operators-own-key"), "{why}");
    });
}

#[test]
fn reads_only_the_threats_it_knows() {
    let body = serde_json::json!({"threat": {"threatTypes": ["MALWARE", "SOCIAL_ENGINEERING_EXTENDED_COVERAGE", "MALWARE"]}});
    assert_eq!(threats(&body), vec![Threat::Malware]);
    assert!(threats(&serde_json::json!({})).is_empty());
}

#[test]
fn never_follows_a_redirect_off_its_host_and_so_never_hands_the_key_there() {
    run(async {
        let vendor = weft_testkit::redirect::Redirecting::start();
        let answer = WebRisk::at(&vendor.url, "the-operators-own-key", &Trust::default())
            .listed("https://shop.weft.test/")
            .await;
        vendor.assert_nothing_followed();
        let Err(ReputationError::Unavailable(why)) = answer else { panic!("{answer:?}") };
        assert!(!why.contains("the-operators-own-key"), "{why}");
    });
}

#[test]
fn reads_no_more_of_an_answer_without_end_than_its_most() {
    run(async {
        let vendor = weft_testkit::endless::Endless::start();
        let answer =
            WebRisk::at(&vendor.url, "a-key", &Trust::default()).listed("https://shop.weft.test/").await;
        assert!(answer.is_err(), "{answer:?}");
        vendor.assert_cut_off_at(weft_ports::MOST_ANSWER);
    });
}
