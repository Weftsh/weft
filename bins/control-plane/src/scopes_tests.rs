use serde_json::{Value, json};

use super::*;

const BRANCH: Guard = Guard::Branch("branch");
const ENVIRONMENTS: Guard = Guard::Environments("environments");
const ENVIRONMENT: Guard = Guard::Environment("environment");
const BYPASS_SCOPE: Guard = Guard::BypassScope("scope");
const RUN: Guard = Guard::Run("deployment");

fn on_shop(reach: Reach) -> Needs {
    Needs::Project { project: "shop".to_owned(), reach }
}

fn said(says: &Value) -> Inputs {
    says.as_object().unwrap().iter().map(|(name, value)| (name.as_str(), value.clone())).collect()
}

/// What a request on shop, whose production branch is main, needs when it says `says`.
fn asks(guard: Guard, says: &Value) -> Needs {
    let found = Found { production_branch: Some("main"), ..Found::default() };
    needs(guard, Some("shop".to_owned()), &said(says), found)
}

#[test]
fn a_deploy_of_the_projects_own_production_branch_needs_production_whatever_it_is_called() {
    let deploy = |production_branch, says: &Value| {
        let found = Found { production_branch, ..Found::default() };
        needs(BRANCH, Some("shop".to_owned()), &said(says), found)
    };
    assert_eq!(deploy(Some("release"), &json!({"branch": "release"})), on_shop(Reach::Production));
    assert_eq!(deploy(Some("release"), &json!({"branch": "main"})), on_shop(Reach::Previews));
    assert_eq!(deploy(Some("release"), &json!({})), on_shop(Reach::Production), "no branch deploys release");
    assert_eq!(
        deploy(None, &json!({"branch": "fix/login"})),
        on_shop(Reach::Production),
        "a project whose branch could not be read may be deploying production"
    );
}

#[test]
fn a_deploy_of_any_branch_but_production_s_is_a_preview() {
    assert_eq!(asks(BRANCH, &json!({"branch": "fix/login"})), on_shop(Reach::Previews));
    assert_eq!(asks(BRANCH, &json!({"branch": "main"})), on_shop(Reach::Production));
    assert_eq!(asks(BRANCH, &json!({})), on_shop(Reach::Production), "no body deploys production's branch");
    assert_eq!(asks(BRANCH, &json!({"dry_run": true})), on_shop(Reach::Production));
}

#[test]
fn what_cannot_be_read_is_taken_to_touch_production() {
    let guards = [
        (BRANCH, "branch"),
        (ENVIRONMENTS, "environments"),
        (ENVIRONMENT, "environment"),
        (BYPASS_SCOPE, "scope"),
        (RUN, "deployment"),
    ];
    for (guard, input) in guards {
        for value in [json!(7), json!(true), json!(["preview"]), json!({"preview": true})] {
            assert_eq!(asks(guard, &json!({input: value})), on_shop(Reach::Production), "{input}: {value}");
        }
    }
    assert_eq!(asks(BRANCH, &json!({"branch": ""})), on_shop(Reach::Production));
    assert_eq!(asks(ENVIRONMENTS, &json!({"environments": "staging"})), on_shop(Reach::Production));
}

#[test]
fn a_variable_set_for_previews_only_is_a_preview() {
    let only_previews = json!({"value": "x", "environments": "preview"});
    assert_eq!(asks(ENVIRONMENTS, &only_previews), on_shop(Reach::Previews));
    for says in [
        json!({"value": "x"}),
        json!({"value": "x", "environments": "production"}),
        json!({"value": "x", "environments": "preview,production"}),
    ] {
        assert_eq!(asks(ENVIRONMENTS, &says), on_shop(Reach::Production), "{says}");
    }
}

/// Naming previews in any field but the one that decides says nothing.
#[test]
fn only_the_input_a_guard_names_decides_it() {
    let elsewhere = json!({"value": "x", "environment": "preview"});
    assert_eq!(asks(ENVIRONMENTS, &elsewhere), on_shop(Reach::Production));
    let both = json!({"environment": "production", "environments": "preview"});
    assert_eq!(asks(ENVIRONMENT, &both), on_shop(Reach::Production));
}

#[test]
fn reading_or_copying_production_s_values_is_production_s() {
    assert_eq!(asks(ENVIRONMENT, &json!({"environment": "preview"})), on_shop(Reach::Previews));
    assert_eq!(asks(ENVIRONMENT, &json!({"environment": "production"})), on_shop(Reach::Production));
    assert_eq!(asks(ENVIRONMENT, &json!({})), on_shop(Reach::Production));
}

#[test]
fn a_bypass_token_that_opens_production_is_production_s() {
    assert_eq!(asks(BYPASS_SCOPE, &json!({})), on_shop(Reach::Previews));
    assert_eq!(asks(BYPASS_SCOPE, &json!({"scope": "previews"})), on_shop(Reach::Previews));
    for scope in ["previews-and-production", "production", "everything"] {
        assert_eq!(asks(BYPASS_SCOPE, &json!({"scope": scope})), on_shop(Reach::Production), "{scope}");
    }
}

#[test]
fn reads_production_changes_the_team_and_who_am_i_need_what_they_say() {
    let nothing = || json!({});
    assert_eq!(asks(Guard::Read, &nothing()), on_shop(Reach::Previews));
    assert_eq!(asks(Guard::Production, &nothing()), on_shop(Reach::Production));
    assert_eq!(asks(Guard::Jobs, &nothing()), on_shop(Reach::Production), "jobs run in production alone");
    assert_eq!(asks(Guard::Blobs, &nothing()), on_shop(Reach::Production), "blobs are production's files");
    assert_eq!(asks(Guard::Team, &nothing()), Needs::Team);
    assert_eq!(asks(Guard::Anyone, &nothing()), Needs::Nothing);
    let no_project = needs(Guard::Read, None, &Inputs::default(), Found::default());
    assert_eq!(no_project, Needs::Team, "a project's guard on a path naming none reaches no agent");
}

#[test]
fn a_run_against_production_or_a_deployment_not_known_to_be_a_preview_is_production_s() {
    let run = |deployment| {
        let found = Found { production_branch: Some("main"), deployment, ..Found::default() };
        needs(RUN, Some("shop".to_owned()), &said(&json!({"command": "ls"})), found)
    };
    assert_eq!(run(Some(EnvTarget::Preview)), on_shop(Reach::Previews));
    assert_eq!(run(Some(EnvTarget::Production)), on_shop(Reach::Production));
    assert_eq!(
        run(None),
        on_shop(Reach::Production),
        "none named runs production's; one not found may be it"
    );
}

#[test]
fn taking_back_a_bypass_token_not_known_to_open_previews_alone_is_production_s() {
    let revoke = |bypass| {
        let found = Found { bypass, ..Found::default() };
        needs(Guard::BypassToken("id"), Some("shop".to_owned()), &said(&json!({"id": "byp_1"})), found)
    };
    assert_eq!(revoke(Some(TokenScope::Previews)), on_shop(Reach::Previews));
    assert_eq!(revoke(Some(TokenScope::PreviewsAndProduction)), on_shop(Reach::Production));
    assert_eq!(revoke(None), on_shop(Reach::Production), "none of the project's, or one that cannot be read");
}
