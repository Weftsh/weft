use super::*;

fn on_shop(reach: Reach) -> Needs {
    Needs::Project { project: "shop".to_owned(), reach }
}

fn asks(guard: Guard, environment: Option<&str>, body: &str) -> Needs {
    let asked = Asked { environment, production_branch: Some("main"), deployment: None };
    needs(guard, Some("shop".to_owned()), asked, &Bytes::from(body.to_owned()))
}

#[test]
fn a_deploy_of_the_projects_own_production_branch_needs_production_whatever_it_is_called() {
    let deploy = |production_branch, body: &str| {
        let asked = Asked { environment: None, production_branch, deployment: None };
        needs(Guard::Branch, Some("shop".to_owned()), asked, &Bytes::from(body.to_owned()))
    };
    assert_eq!(deploy(Some("release"), r#"{"branch":"release"}"#), on_shop(Reach::Production));
    assert_eq!(deploy(Some("release"), r#"{"branch":"main"}"#), on_shop(Reach::Previews));
    assert_eq!(deploy(Some("release"), ""), on_shop(Reach::Production), "no branch deploys release");
    assert_eq!(
        deploy(None, r#"{"branch":"fix/login"}"#),
        on_shop(Reach::Production),
        "a project whose branch could not be read may be deploying production"
    );
}

#[test]
fn a_deploy_of_any_branch_but_production_s_is_a_preview() {
    assert_eq!(asks(Guard::Branch, None, r#"{"branch":"fix/login"}"#), on_shop(Reach::Previews));
    assert_eq!(asks(Guard::Branch, None, r#"{"branch":"main"}"#), on_shop(Reach::Production));
    assert_eq!(
        asks(Guard::Branch, None, ""),
        on_shop(Reach::Production),
        "no body deploys production's branch"
    );
    assert_eq!(asks(Guard::Branch, None, r#"{"dry_run":true}"#), on_shop(Reach::Production));
}

#[test]
fn a_body_that_cannot_be_read_is_taken_to_touch_production() {
    for body in ["not json", r#"{"branch":7}"#, r#"{"branch":""}"#, "[]"] {
        assert_eq!(asks(Guard::Branch, None, body), on_shop(Reach::Production), "{body}");
    }
    assert_eq!(asks(Guard::Environments, None, r#"{"environments":"staging"}"#), on_shop(Reach::Production));
}

#[test]
fn a_variable_set_for_previews_only_is_a_preview() {
    let only_previews = r#"{"value":"x","environments":"preview"}"#;
    assert_eq!(asks(Guard::Environments, None, only_previews), on_shop(Reach::Previews));
    for body in [
        r#"{"value":"x"}"#,
        r#"{"value":"x","environments":"production"}"#,
        r#"{"value":"x","environments":"preview,production"}"#,
    ] {
        assert_eq!(asks(Guard::Environments, None, body), on_shop(Reach::Production), "{body}");
    }
}

#[test]
fn pulling_production_s_values_is_production_s() {
    assert_eq!(asks(Guard::Environment, Some("preview"), ""), on_shop(Reach::Previews));
    assert_eq!(asks(Guard::Environment, Some("production"), ""), on_shop(Reach::Production));
}

#[test]
fn a_bypass_token_that_opens_production_is_production_s() {
    assert_eq!(asks(Guard::BypassScope, None, ""), on_shop(Reach::Previews));
    assert_eq!(asks(Guard::BypassScope, None, r#"{"scope":"previews"}"#), on_shop(Reach::Previews));
    for scope in ["previews-and-production", "production", "everything"] {
        let body = format!(r#"{{"scope":"{scope}"}}"#);
        assert_eq!(asks(Guard::BypassScope, None, &body), on_shop(Reach::Production), "{scope}");
    }
}

#[test]
fn reads_production_changes_the_team_and_who_am_i_need_what_they_say() {
    assert_eq!(asks(Guard::Read, None, ""), on_shop(Reach::Previews));
    assert_eq!(asks(Guard::Production, None, ""), on_shop(Reach::Production));
    assert_eq!(asks(Guard::Jobs, None, ""), on_shop(Reach::Production), "jobs run in production alone");
    assert_eq!(asks(Guard::Blobs, None, ""), on_shop(Reach::Production), "blobs are production's files");
    assert_eq!(asks(Guard::Team, None, ""), Needs::Team);
    assert_eq!(asks(Guard::Anyone, None, ""), Needs::Nothing);
    let no_project = needs(Guard::Read, None, Asked::default(), &Bytes::new());
    assert_eq!(no_project, Needs::Team, "a project's guard on a path naming none reaches no agent");
}

#[test]
fn a_run_against_production_or_a_deployment_not_known_to_be_a_preview_is_production_s() {
    let run = |deployment| {
        let asked = Asked { environment: None, production_branch: Some("main"), deployment };
        needs(Guard::Run, Some("shop".to_owned()), asked, &Bytes::from(r#"{"command":"ls"}"#))
    };
    assert_eq!(run(Some(EnvTarget::Preview)), on_shop(Reach::Previews));
    assert_eq!(run(Some(EnvTarget::Production)), on_shop(Reach::Production));
    assert_eq!(
        run(None),
        on_shop(Reach::Production),
        "none named runs production's; one not found may be it"
    );
}
