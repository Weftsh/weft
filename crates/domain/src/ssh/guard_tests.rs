use super::*;
use crate::lockdown::lockdown_rules;

const NOW: Timestamp = Timestamp::from_millis(1_796_220_185_123);

fn chosen(text: &str) -> GuardChoice {
    GuardChoice::read(Ok(Some(text)), Ok(None))
}

fn by_default(firewall: Option<&str>) -> GuardChoice {
    GuardChoice::read(Ok(None), Ok(firewall))
}

/// Off, and why.
fn unclear(choice: &GuardChoice) -> &str {
    assert!(!choice.on(), "{choice:?}");
    match choice {
        GuardChoice::Unclear(why) => why.as_str(),
        known => panic!("{known:?} says no reason"),
    }
}

#[test]
fn takes_what_root_chose_whatever_the_server_is() {
    let locked = lockdown_rules(LOCKDOWN_TABLE, "80", "443");
    for firewall in [Ok(None), Ok(Some(locked.as_str())), Err("Permission denied")] {
        for (text, on) in [("on", true), ("off", false), ("on\n", true), (" \toff \r\n\n", false)] {
            let choice = GuardChoice::read(Ok(Some(text)), firewall);
            assert_eq!((&choice, choice.on()), (&GuardChoice::Chosen(on), on), "{text:?}");
        }
    }
}

#[test]
fn is_on_by_default_only_where_weft_made_the_server() {
    let app_ports = "table inet weft {\n\tchain input {\n\t}\n}\n";
    let made = format!("{app_ports}{}", lockdown_rules(LOCKDOWN_TABLE, "80", "443"));
    assert_eq!(by_default(Some(&made)), GuardChoice::Default(true));
    assert!(by_default(Some(&made)).on());
    let commented = made.replace("table inet weft_lockdown", "# table inet weft_lockdown");
    let another = lockdown_rules("weft_lockdown_test", "80", "443");
    let deleted = "table inet weft_lockdown\ndelete table inet weft_lockdown\n";
    for firewall in [None, Some(""), Some(app_ports), Some(&commented), Some(&another), Some(deleted)] {
        let choice = by_default(firewall);
        assert_eq!((&choice, choice.on()), (&GuardChoice::Default(false), false), "{firewall:?}");
    }
}

#[test]
fn is_off_and_says_why_when_the_choice_cannot_be_known() {
    for text in ["", "\n", "ON", "yes", "on off", "on\noff", "# on"] {
        let choice = chosen(text);
        let why = unclear(&choice);
        assert!(why.starts_with("/etc/weft/ssh-guard holds neither on nor off: `"), "{text:?}: {why}");
    }
    assert_eq!(unclear(&chosen("yes\n")), "/etc/weft/ssh-guard holds neither on nor off: `yes`");
    let locked = lockdown_rules(LOCKDOWN_TABLE, "80", "443");
    assert_eq!(
        unclear(&GuardChoice::read(Err("Permission denied"), Ok(Some(&locked)))),
        "/etc/weft/ssh-guard cannot be read: Permission denied"
    );
    assert_eq!(
        unclear(&GuardChoice::read(Ok(None), Err("Permission denied"))),
        "/etc/weft/firewall.nft cannot be read: Permission denied"
    );
}

/// What a reader of the file knows from `json` at `NOW`.
fn known(json: &str) -> Option<GuardReport> {
    GuardReport::known(serde_json::from_str(json), NOW)
}

#[test]
fn reads_back_the_report_it_wrote_which_names_no_address() {
    for report in [
        GuardReport { on: true, blocked: 3, written_at: NOW },
        GuardReport { on: false, blocked: 0, written_at: NOW },
    ] {
        assert_eq!(known(&serde_json::to_string(&report).unwrap()), Some(report));
    }
    let report = GuardReport { on: true, blocked: 3, written_at: NOW };
    assert_eq!(
        serde_json::to_string(&report).unwrap(),
        r#"{"on":true,"blocked":3,"written_at":1796220185123}"#,
        "this and nothing more"
    );
}

#[test]
fn passes_over_what_a_newer_service_adds() {
    let newer = r#"{"on":true,"blocked":3,"written_at":1796220185123,"since":{"boot":[1]}}"#;
    assert_eq!(known(newer), Some(GuardReport { on: true, blocked: 3, written_at: NOW }));
}

#[test]
fn knows_nothing_from_a_report_five_minutes_off() {
    let at = |written_at| {
        GuardReport::known(Ok::<_, ()>(GuardReport { on: true, blocked: 3, written_at }), NOW).is_some()
    };
    let (five, more) = (Duration::from_secs(300), Duration::from_millis(300_001));
    assert_eq!((at(NOW.minus(five)), at(NOW.minus(more))), (true, false), "old");
    assert_eq!((at(NOW.plus(five)), at(NOW.plus(more))), (true, false), "ahead");
    assert!(!at(Timestamp::from_millis(0)) && !at(Timestamp::from_millis(u64::MAX)));
}

#[test]
fn knows_nothing_from_what_is_no_report() {
    for json in [
        "",
        "null",
        "[]",
        "{}",
        r#"{"on":true,"blocked":3"#,
        r#"{"on":true,"written_at":1796220185123}"#,
        r#"{"on":"yes","blocked":3,"written_at":1796220185123}"#,
        r#"{"on":true,"blocked":-1,"written_at":1796220185123}"#,
    ] {
        assert_eq!(known(json), None, "{json}");
    }
}
