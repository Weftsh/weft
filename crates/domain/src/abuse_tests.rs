use super::*;
use crate::names::project_scope;

const OURS: OurDomains<'static> = OurDomains { platform: "weft.app", previews: "weft.dev" };

fn address(raw: &str) -> Result<(String, String), ReportError> {
    reported_address(raw).map(|a| (a.url, a.host))
}

#[test]
fn reads_an_address_as_a_person_pastes_it() {
    let read = |url: &str, host: &str| Ok((url.to_owned(), host.to_owned()));
    assert_eq!(
        address("https://shop.weft.app/login?next=/"),
        read("https://shop.weft.app/login?next=/", "shop.weft.app")
    );
    assert_eq!(address("  http://Shop.Weft.App:8080/ "), read("http://Shop.Weft.App:8080/", "shop.weft.app"));
    assert_eq!(address("shop.weft.app/login"), read("https://shop.weft.app/login", "shop.weft.app"));
    assert_eq!(
        address("https://user:pw@shop.weft.app./"),
        read("https://user:pw@shop.weft.app./", "shop.weft.app")
    );
}

#[test]
fn refuses_what_is_not_a_web_address() {
    for raw in [
        "",
        "javascript:alert(1)",
        "ftp://shop.weft.app/",
        "localhost",
        "https://shop_weft.app/",
        "a..b",
        "http://",
    ] {
        assert_eq!(address(raw), Err(ReportError::NotAnAddress), "{raw:?}");
    }
    let long = format!("https://shop.weft.app/{}", "a".repeat(ADDRESS_MAX));
    assert_eq!(address(&long), Err(ReportError::TooLong("The address", ADDRESS_MAX)));
}

#[test]
fn reads_which_project_a_scoped_name_on_our_domains_belongs_to() {
    let scope = project_scope(&ProjectId::parse("prj_1").unwrap());
    let named = |host: &str| project_named_by(host, OURS).map(|slug| slug.as_str().to_owned());
    let scoped =
        |host: &str| project_scoped_by(host, OURS).map(|(slug, scope)| (slug.as_str().to_owned(), scope));
    assert_eq!(named(&format!("shop-{scope}.weft.app")), Some("shop".to_owned()));
    assert_eq!(scoped(&format!("SHOP-{scope}.weft.app.")), Some(("shop".to_owned(), scope.clone())));
    assert_eq!(
        scoped(&format!("fix-login--shop-{scope}.weft.dev")),
        Some(("shop".to_owned(), scope.clone()))
    );
    assert_eq!(named("shop.weft.app"), None, "a host without a scope is not ours");
    assert_eq!(named("weft.app"), None);
    assert_eq!(named(&format!("a.shop-{scope}.weft.app")), None);
    assert_eq!(named("shop.example.com"), None);
    assert_eq!(named(&format!("shop-{scope}.weft.dev")), None, "a preview name always names its branch");
}

#[test]
fn reads_the_reason_whatever_its_case() {
    assert_eq!(ReportReason::parse(" Phishing "), Some(ReportReason::Phishing));
    assert_eq!(ReportReason::parse("scam"), None);
    for reason in ReportReason::ALL {
        assert_eq!(ReportReason::parse(reason.as_str()), Some(reason));
    }
}

#[test]
fn holds_what_a_reporter_says_to_its_length() {
    assert_eq!(report_details("  saw a bank's page "), Ok("saw a bank's page".to_owned()));
    let long = "é".repeat(DETAILS_MAX + 1);
    assert_eq!(report_details(&long), Err(ReportError::TooLong("What you saw", DETAILS_MAX)));
    assert_eq!(report_details(&"é".repeat(DETAILS_MAX)).map(|d| d.chars().count()), Ok(DETAILS_MAX));
    assert_eq!(report_contact(Some("  ")), Ok(None));
    assert_eq!(report_contact(Some(" me@example.com ")), Ok(Some("me@example.com".to_owned())));
    assert!(report_contact(Some(&"a".repeat(CONTACT_MAX + 1))).is_err());
}

#[test]
fn says_who_took_a_project_down_and_why() {
    let takedown = Takedown {
        project: ProjectId::parse("prj_1").unwrap(),
        by: TakenDownBy::Operator,
        reason: "Phishing for a bank's customers".to_owned(),
        at: Timestamp::from_millis(0),
    };
    assert_eq!(
        takedown.said(),
        "taken down by this control plane's operator: Phishing for a bank's customers"
    );
    assert!(takedown.refusal("shop").starts_with(
        "shop was taken down by this control plane's operator: Phishing for a bank's customers. Its names are out of DNS"
    ));
    let checked = Takedown { by: TakenDownBy::Check, ..takedown };
    assert!(checked.said().starts_with("taken down by this control plane's reputation check: "));
}

#[test]
fn a_takedown_always_gives_a_reason_the_team_can_read() {
    assert_eq!(takedown_reason("  "), Err(TakedownError::NoReason));
    assert_eq!(takedown_reason(" Phishing "), Ok("Phishing".to_owned()));
    assert_eq!(takedown_reason(&"x".repeat(TAKEDOWN_REASON_MAX + 1)), Err(TakedownError::TooLong));
}

#[test]
fn reads_back_every_state_and_who_by_as_stored() {
    for state in [ReportState::Open, ReportState::TakenDown, ReportState::Dismissed] {
        assert_eq!(ReportState::parse(state.as_str()), Some(state));
    }
    for by in [TakenDownBy::Operator, TakenDownBy::Check] {
        assert_eq!(TakenDownBy::parse(by.as_str()), Some(by));
    }
    for by in [Reporter::Someone, Reporter::Check] {
        assert_eq!(Reporter::parse(by.as_str()), Some(by));
    }
}

#[test]
fn keeps_what_the_latest_reports_said_once_each() {
    let at = Timestamp::from_millis;
    let said = |details: &str, seconds: u64| Said {
        url: "https://shop.weft.test/login".to_owned(),
        details: details.to_owned(),
        contact: None,
        at: at(seconds),
    };
    let mut report = Report {
        id: "abr_1".to_owned(),
        address: reported_address("https://shop.weft.test/login").unwrap(),
        project: ProjectId::parse("prj_shop").unwrap(),
        team: TeamId::parse("team_a").unwrap(),
        reason: ReportReason::Phishing,
        details: "testing the form".to_owned(),
        contact: None,
        by: Reporter::Someone,
        times: 1,
        first_at: at(0),
        last_at: at(0),
        state: ReportState::Open,
        latest: Vec::new(),
        deleted_as: None,
    };
    for (n, words) in ["testing the form", "a", "b", "a", "c", "d", "e", "f"].into_iter().enumerate() {
        report.keep(said(words, n as u64));
    }
    let kept: Vec<&str> = report.latest.iter().map(|said| said.details.as_str()).collect();
    assert_eq!(kept, ["a", "c", "d", "e", "f"], "the first's own words are its own, and each is kept once");
    assert_eq!(report.latest[0].at, at(3), "as it was last said");
}
