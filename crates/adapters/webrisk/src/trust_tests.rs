//! Whose word the client takes for Web Risk's certificate (decision 2228): Mozilla's authorities', and where those refuse
//! it, those in the file the operator named.

use std::path::PathBuf;

use weft_testkit::own_authority::OwnAuthority;

use super::*;

fn google() -> OwnAuthority {
    OwnAuthority::start(|_| (200, r#"{"threat":{"threatTypes":["MALWARE"]}}"#))
}

fn listed(url: &str, file: Option<PathBuf>) -> Result<Vec<Threat>, ReputationError> {
    WebRisk::at(url, "the-operators-own-key", &Trust::new(file)).inner.search("https://shop.weft.test/")
}

#[test]
fn is_answered_by_the_authority_the_operator_named() {
    let google = google();
    assert_eq!(listed(&google.url, Some(google.file())).expect("the threats"), [Threat::Malware]);
    assert_eq!(google.reached().len(), 1, "{:?}", google.reached());
}

#[test]
fn is_refused_without_that_authority_and_web_risk_hears_nothing() {
    let (google, another) = (google(), google());
    let missing = another.file().with_file_name("missing.pem");
    for file in [None, Some(another.file()), Some(missing)] {
        let names = file.as_ref().map(|file| file.display().to_string()).unwrap_or_default();
        let Err(ReputationError::Unavailable(why)) = listed(&google.url, file) else {
            panic!("answered by a certificate nobody vouched for, with the file {names:?}")
        };
        assert!(why.contains("UnknownIssuer") && why.contains(&names), "{why}");
        assert!(!why.contains("the-operators-own-key"), "{why}");
    }
    assert_eq!(google.reached(), [""; 0]);
}
