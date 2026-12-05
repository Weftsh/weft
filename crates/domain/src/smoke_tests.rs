use super::{ScreenshotToken, SmokeTest};

const TOKEN: &str = "0123456789abcdef0123456789abcdef";

fn answered(status: Option<u16>, millis: u64, note: Option<&str>) -> SmokeTest {
    SmokeTest { status, millis, note: note.map(str::to_owned), screenshot: None }
}

#[test]
fn says_how_the_front_page_answered_and_how_long_it_took() {
    assert_eq!(answered(Some(200), 312, None).said(), "GET / answered 200 in 312 ms");
    assert_eq!(answered(Some(500), 4_150, None).said(), "GET / answered 500 in 4.1 s");
    assert_eq!(
        answered(None, 30_000, Some("nothing answered in 30 s")).said(),
        "GET / got no answer in 30.0 s: nothing answered in 30 s"
    );
}

#[test]
fn says_why_a_front_page_that_answered_has_no_screenshot() {
    let note = Some("no screenshot: Chrome took longer than 60 s");
    assert_eq!(
        answered(Some(200), 4, note).said(),
        "GET / answered 200 in 4 ms; no screenshot: Chrome took longer than 60 s"
    );
}

#[test]
fn keeps_a_note_to_one_line_of_its_longest() {
    let long = format!("first\nsecond {}", "x".repeat(400));
    let kept = answered(None, 1, Some(&long)).bounded();
    let note = kept.note.unwrap();
    assert!(note.starts_with("first second x"), "{note}");
    assert_eq!(note.chars().count(), super::LONGEST_SMOKE_NOTE);
    assert_eq!(answered(None, 1, Some(" \n ")).bounded().note, None);
}

#[test]
fn a_screenshots_name_is_32_lowercase_hex_digits_and_nothing_else() {
    assert_eq!(ScreenshotToken::parse(TOKEN).unwrap().path(), format!("/_weft/screenshots/{TOKEN}.png"));
    for bad in ["", "0123", &TOKEN.to_uppercase(), &format!("{TOKEN}0"), "0123456789abcdef0123456789abcdeg"] {
        assert!(ScreenshotToken::parse(bad).is_err(), "{bad}");
    }
    // Nothing a comment would read as markup gets in.
    assert!(ScreenshotToken::parse("0123456789abcdef0123456789ab)[x]").is_err());
}

#[test]
fn finds_a_screenshot_only_at_its_own_address() {
    let token = ScreenshotToken::parse(TOKEN).unwrap();
    assert_eq!(ScreenshotToken::of_path(&token.path()), Some(token));
    for path in [
        format!("/_weft/screenshots/{TOKEN}"),
        format!("/_weft/screenshots/{TOKEN}.png/x"),
        format!("/_weft/screenshots/../{TOKEN}.png"),
        format!("/_weft/screenshot/{TOKEN}.png"),
        format!("/x/_weft/screenshots/{TOKEN}.png"),
    ] {
        assert_eq!(ScreenshotToken::of_path(&path), None, "{path}");
    }
}

#[test]
fn reads_back_what_it_writes_and_refuses_a_name_it_would_not_make() {
    let test = SmokeTest {
        screenshot: Some(ScreenshotToken::parse(TOKEN).unwrap()),
        ..answered(Some(200), 9, None)
    };
    let json = serde_json::to_string(&test).unwrap();
    assert_eq!(json, format!(r#"{{"status":200,"millis":9,"screenshot":"{TOKEN}"}}"#));
    assert_eq!(serde_json::from_str::<SmokeTest>(&json).unwrap(), test);
    assert!(serde_json::from_str::<SmokeTest>(r#"{"millis":1,"screenshot":"../../etc"}"#).is_err());
}
