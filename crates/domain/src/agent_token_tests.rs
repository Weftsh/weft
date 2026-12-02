use super::*;

fn scope(project: &str, reach: Reach) -> AgentScope {
    AgentScope { project: ProjectSlug::parse(project).unwrap(), reach }
}

fn on(project: &str, reach: Reach) -> Needs {
    Needs::Project { project: project.to_owned(), reach }
}

#[test]
fn a_previews_token_reads_and_changes_previews_of_its_project() {
    let previews = scope("shop", Reach::Previews);
    assert_eq!(allows(&previews, &on("shop", Reach::Previews)), Ok(()));
    assert_eq!(allows(&previews, &Needs::Nothing), Ok(()));
}

#[test]
fn a_previews_token_cannot_touch_production() {
    let previews = scope("shop", Reach::Previews);
    let refused = allows(&previews, &on("shop", Reach::Production)).unwrap_err();
    assert_eq!(refused, Refused::Production { project: ProjectSlug::parse("shop").unwrap() });
    assert!(refused.to_string().contains("reaches the previews of shop only"), "{refused}");
}

#[test]
fn a_production_token_reaches_all_of_its_project() {
    let production = scope("shop", Reach::Production);
    assert_eq!(allows(&production, &on("shop", Reach::Production)), Ok(()));
    assert_eq!(allows(&production, &on("shop", Reach::Previews)), Ok(()));
}

#[test]
fn no_agent_token_reaches_another_project_or_the_team() {
    for reach in [Reach::Previews, Reach::Production] {
        let token = scope("shop", reach);
        let other = allows(&token, &on("blog", Reach::Previews)).unwrap_err();
        assert!(other.to_string().contains("reaches shop only, not blog"), "{other}");
        assert_eq!(allows(&token, &Needs::Team), Err(Refused::Team));
    }
}

#[test]
fn a_token_works_for_one_to_a_year_of_days() {
    let now = Timestamp::from_millis(1_000);
    assert_eq!(expires_at(now, 1).unwrap(), Timestamp::from_millis(1_000 + 86_400_000));
    assert!(expires_at(now, MOST_DAYS).is_ok());
    assert_eq!(expires_at(now, 0), Err(TokenError::Days(0)));
    assert_eq!(expires_at(now, MOST_DAYS + 1), Err(TokenError::Days(MOST_DAYS + 1)));
}

#[test]
fn reads_a_reach_and_a_name() {
    assert_eq!(Reach::parse("previews"), Ok(Reach::Previews));
    assert_eq!(Reach::parse("production"), Ok(Reach::Production));
    assert!(Reach::parse("billing").is_err());
    assert_eq!(check_token_name("ci-release.2"), Ok(()));
    for bad in ["", "two words", "a/b", &"x".repeat(41)] {
        assert!(check_token_name(bad).is_err(), "{bad:?}");
    }
}
