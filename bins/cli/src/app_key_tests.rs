use weft_contracts::RedeployView;

use super::*;

const MINUTE: u64 = 60_000;

fn view(rotated: Option<(&str, u64)>, holds: Option<bool>) -> AppKeyView {
    AppKeyView {
        project: "shop".to_owned(),
        rotations: u32::from(rotated.is_some()),
        rotated_by: rotated.map(|(by, _)| by.to_owned()),
        rotated_at: rotated.map(|(_, at)| at),
        production_holds_it: holds,
        production_serves_preview: None,
    }
}

#[test]
fn says_who_rotated_the_key_last_and_whether_production_holds_it() {
    let shown = |view| text(&AppKeyDone::Shown(view), 3 * MINUTE);
    assert_eq!(
        shown(view(None, Some(true))),
        "shop's production key (WEFT_TOKEN) was never rotated. Production holds the key now in use."
    );
    assert_eq!(
        shown(view(Some(("octocat", MINUTE)), Some(true))),
        "shop's production key (WEFT_TOKEN) was rotated by octocat 2m ago. Production holds the key now in use."
    );
    let stale = shown(view(Some(("octocat", MINUTE)), Some(false)));
    assert!(stale.contains("Production holds a key rotated since, which is refused"), "{stale}");
    assert!(stale.ends_with("(`weft deploy shop`)."), "{stale}");
    assert!(shown(view(None, None)).contains("Production serves nothing yet"));
}

#[test]
fn says_production_serves_a_preview_and_how_to_build_it_as_productions_however_often_the_key_was_rotated() {
    for rotated in [None, Some(("octocat", MINUTE))] {
        let serves = Some("rev_5".to_owned());
        let key = AppKeyView { production_serves_preview: serves, ..view(rotated, Some(false)) };
        let said = text(&AppKeyDone::Shown(key), 3 * MINUTE);
        assert!(
            said.contains("Production serves rev_5, made as a preview, which holds the previews' key"),
            "{said}"
        );
        assert!(said.ends_with("(`weft promote shop rev_5`)."), "{said}");
    }
}

#[test]
fn says_the_old_key_is_refused_and_what_was_deployed_again_or_why_not() {
    let redeploy = RedeployView {
        environment: "production".to_owned(),
        branch: "main".to_owned(),
        commit: "abc1234".to_owned(),
        deployment: Some("rev_2".to_owned()),
        url: "https://shop.weft.test".to_owned(),
    };
    let key = view(Some(("octocat", MINUTE)), Some(false));
    let deployed = AppKeyRotated { key: key.clone(), redeploys: vec![redeploy], kept: Vec::new() };
    let said = text(&AppKeyDone::Rotated(deployed), MINUTE);
    assert!(
        said.starts_with("shop's production key (WEFT_TOKEN) was rotated: the old key is refused"),
        "{said}"
    );
    assert!(said.contains("Deploying production again (rev_2, main at abc1234)"), "{said}");
    assert!(!said.contains("Until production is deployed again"), "{said}");
    let why = "Nothing was deployed again: shop was taken down".to_owned();
    let kept = AppKeyRotated { key, redeploys: Vec::new(), kept: vec![why.clone()] };
    let said = text(&AppKeyDone::Rotated(kept), MINUTE);
    assert!(said.contains(&why), "{said}");
    assert!(said.ends_with("its app's key is refused."), "{said}");
}
