use std::time::Duration;

use super::*;

const MINUTE: Duration = Duration::from_secs(60);

fn address(text: &str) -> EmailAddress {
    EmailAddress::parse(text).unwrap()
}

fn entry(what: &str, why: &str) -> Activity {
    Activity {
        team: TeamId::parse("team_gh_acme").unwrap(),
        at: Timestamp::from_millis(1_796_220_185_123),
        by: "weft".to_owned(),
        what: what.to_owned(),
        why: why.to_owned(),
        done: true,
    }
}

#[test]
fn takes_an_ordinary_address_lowercase_and_trimmed() {
    assert_eq!(address("  Ops@Example.COM ").as_str(), "ops@example.com");
    assert_eq!(address("alerts+weft@mail.acme.co.uk").as_str(), "alerts+weft@mail.acme.co.uk");
    assert_eq!(address("a.b-c_d@xn--bcher-kva.example").as_str(), "a.b-c_d@xn--bcher-kva.example");
}

#[test]
fn refuses_an_address_that_could_split_a_header_or_name_a_second_recipient() {
    for text in [
        "ops@example.com\r\nBcc: everyone@example.com",
        "ops@example.com\nBcc: everyone@example.com",
        "ops@exam\rple.com",
        "ops@example.com, everyone@example.com",
        "ops@example.com;everyone@example.com",
        "Ops <ops@example.com>",
        "\"ops\"@example.com",
        "ops@example.com\u{0}",
        "o ps@example.com",
        "ops@[127.0.0.1]",
        "ops(comment)@example.com",
    ] {
        let refused = EmailAddress::parse(text).unwrap_err().to_string();
        assert!(refused.contains("is not an email address"), "{text:?}: {refused}");
        assert!(!refused.contains('\r') && !refused.contains('\n'), "the refusal is one line: {refused:?}");
    }
}

#[test]
fn refuses_what_has_no_name_or_no_domain_with_a_dot() {
    for text in [
        "",
        "ops",
        "@example.com",
        "ops@",
        "ops@localhost",
        "ops@@example.com",
        "ops@a@example.com",
        ".ops@example.com",
        "ops.@example.com",
        "o..ps@example.com",
        "ops@-example.com",
        "ops@example-.com",
        "ops@example..com",
        "ops@exämple.com",
        "öps@example.com",
    ] {
        assert!(EmailAddress::parse(text).is_err(), "{text:?} was taken");
    }
}

#[test]
fn refuses_an_address_longer_than_a_mail_path_holds() {
    let name = "a".repeat(64);
    let domain = format!("{}.{}.{}.example", "b".repeat(63), "c".repeat(63), "d".repeat(53));
    let longest = format!("{name}@{domain}");
    assert_eq!(longest.len(), 254);
    assert!(EmailAddress::parse(&longest).is_ok());
    assert!(EmailAddress::parse(&format!("{name}@x{domain}")).is_err());
    assert!(EmailAddress::parse(&format!("{}@example.com", "a".repeat(65))).is_err());
}

#[test]
fn a_confirmation_mail_carries_its_link_and_says_nothing_more_comes_unasked() {
    let link = "https://weft.example/alerts/confirm?token=abc";
    let mail = confirmation_mail(&address("ops@example.com"), &TeamId::parse("team_gh_acme").unwrap(), link);
    assert_eq!(mail.to.as_str(), "ops@example.com");
    assert_eq!(mail.subject, "Confirm Weft alerts");
    assert!(mail.text.contains(&format!("\n{link}\n")), "{}", mail.text);
    assert!(mail.text.contains("team_gh_acme"), "{}", mail.text);
    assert!(
        mail.text.contains("nothing more is sent to ops@example.com unless it is confirmed"),
        "{}",
        mail.text
    );
}

#[test]
fn an_alert_mail_says_what_why_when_where_it_shows_and_how_to_stop() {
    let went = entry(
        "srv_1 went offline: its apps keep serving as they were, and deploys to it wait until it is back",
        "its agent has not called for 2 minutes",
    );
    let mail = alert_mail(&went, &address("ops@example.com"), "https://weft.example/");
    assert_eq!(mail.subject, "Weft: srv_1 went offline");
    assert_eq!(
        mail.text,
        "srv_1 went offline: its apps keep serving as they were, and deploys to it wait until it is back\n\n\
         Why: its agent has not called for 2 minutes\nWhen: 2026-12-02T14:03:05.123Z\nTeam: team_gh_acme\n\n\
         It is in the team's activity log: https://weft.example/team/?tab=activity\n\n\
         ops@example.com gets these because it confirmed Weft's alerts for team_gh_acme. To stop them, run \
         `weft alerts remove ops@example.com`, or remove it on https://weft.example/team/?tab=alerts\n"
    );
}

#[test]
fn an_alert_subject_is_what_was_done_up_to_its_first_colon_on_one_line() {
    let subject = |what: &str| alert_mail(&entry(what, ""), &address("a@b.co"), "https://w.example").subject;
    assert_eq!(
        subject("srv_1 is back online after 12 minutes"),
        "Weft: srv_1 is back online after 12 minutes"
    );
    assert_eq!(
        subject("shop's production is down [prj_1]: 502 from https://shop.weft.example"),
        "Weft: shop's production is down [prj_1]"
    );
    assert_eq!(
        subject("added srv_a in hetzner, near its limit: 4 of 5 servers, so one more and Weft adds no more"),
        "Weft: added srv_a in hetzner, near its limit"
    );
    assert_eq!(subject("took shop down"), "Weft: took shop down");
    assert_eq!(subject("a\r\nBcc: x@y.z"), "Weft: a  Bcc");
    let long = subject(&"x".repeat(400));
    assert_eq!(long.chars().count(), "Weft: ".len() + LONGEST_SUBJECT + 1);
    assert!(long.ends_with('…'));
}

#[test]
fn a_failed_send_waits_one_minute_then_doubles_up_to_an_hour() {
    let waits: Vec<u64> = (1..=9).map(|tries| retry_in(tries).as_secs() / 60).collect();
    assert_eq!(waits, [1, 2, 4, 8, 16, 32, 60, 60, 60]);
    assert_eq!(retry_in(0), MINUTE);
    assert_eq!(retry_in(u32::MAX), 60 * MINUTE);
}

#[test]
fn an_alert_is_given_up_a_day_after_it_was_raised() {
    let raised = Timestamp::from_millis(0);
    let soon = raised.plus(3 * MINUTE);
    assert_eq!(AlertEnd::after_failure(raised, 2, soon), AlertEnd::Retry(soon.plus(2 * MINUTE)));
    let late = raised.plus(GIVE_UP_AFTER - 60 * MINUTE);
    assert_eq!(AlertEnd::after_failure(raised, 30, late), AlertEnd::Retry(raised.plus(GIVE_UP_AFTER)));
    let later = late.plus(MINUTE);
    assert_eq!(AlertEnd::after_failure(raised, 31, later), AlertEnd::GaveUp);
}

#[test]
fn says_what_the_outbox_keeps_for_each_end() {
    let states: Vec<&str> =
        [AlertEnd::Sent, AlertEnd::Held, AlertEnd::Retry(Timestamp::from_millis(1)), AlertEnd::GaveUp]
            .into_iter()
            .map(AlertEnd::state)
            .collect();
    assert_eq!(states, ["sent", "held", "waiting", "gave up"]);
}

#[test]
fn an_address_is_confirmed_once_it_has_a_time() {
    let waiting =
        AlertAddress { address: address("a@b.co"), added_at: Timestamp::from_millis(0), confirmed_at: None };
    assert!(!waiting.confirmed());
    assert!(AlertAddress { confirmed_at: Some(Timestamp::from_millis(5)), ..waiting }.confirmed());
}

/// `text` named, and confirmed at so many milliseconds.
fn confirmed(text: &str, at: Option<u64>) -> AlertAddress {
    AlertAddress {
        address: address(text),
        added_at: Timestamp::from_millis(0),
        confirmed_at: at.map(Timestamp::from_millis),
    }
}

#[test]
fn an_export_goes_to_the_first_address_confirmed_a_session_s_length_ago() {
    let now = Timestamp::from_millis(1_000).plus(SESSION_LENGTH);
    let (waiting, new) = (confirmed("waiting@b.co", None), confirmed("new@b.co", Some(1_001)));
    let (exactly, older) = (confirmed("exactly@b.co", Some(1_000)), confirmed("older@b.co", Some(999)));
    let named = [waiting, new, exactly, older];
    assert_eq!(export_address(&named, now), Ok(&address("exactly@b.co")));
}

#[test]
fn with_no_address_old_enough_an_export_says_which_will_be_first_and_when() {
    let now = Timestamp::from_millis(5_000);
    let named =
        [confirmed("a@b.co", None), confirmed("b@b.co", Some(4_000)), confirmed("c@b.co", Some(3_000))];
    let wait = SESSION_LENGTH - Duration::from_secs(2);
    assert_eq!(export_address(&named, now), Err(NoExportAddress::TooNew { first: address("c@b.co"), wait }));
    assert_eq!(export_address(&named[..1], now), Err(NoExportAddress::NoneConfirmed));
    assert_eq!(export_address(&[], now), Err(NoExportAddress::NoneConfirmed));
}
