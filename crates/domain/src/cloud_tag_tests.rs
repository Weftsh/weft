use super::*;
use crate::GitHubLogin;

#[test]
fn team_do_tag_is_weft_team_plus_the_sanitized_id() {
    assert_eq!(team_do_tag(&TeamId::first()), "weft-team-team_default");
    let login = GitHubLogin::parse("octocat").unwrap();
    assert_eq!(team_do_tag(&TeamId::own(&login)), "weft-team-team_gh_octocat");
}

#[test]
fn sanitize_do_tag_lowercases_and_replaces_what_digitalocean_refuses() {
    assert_eq!(sanitize_do_tag("Team.GH/Octocat!"), "team-gh-octocat-");
    assert_eq!(sanitize_do_tag("a:b-c_d1"), "a:b-c_d1");
    assert_eq!(sanitize_do_tag(&"A".repeat(300)).len(), 255);
}

#[test]
fn do_firewall_tags_are_the_platform_tag_and_the_team_tag() {
    assert_eq!(do_firewall_tags(&TeamId::first()), ["weft".to_owned(), "weft-team-team_default".to_owned()]);
}

#[test]
fn team_do_tag_never_exceeds_digitalocean_s_255() {
    let long = format!("team_{}", "a".repeat(59));
    let id = TeamId::parse(&long).unwrap();
    let tag = team_do_tag(&id);
    assert!(tag.len() <= 255);
    assert!(tag.starts_with("weft-team-"));
    // A raw string longer than 255 is truncated after the prefix.
    assert_eq!(sanitize_do_tag(&"x".repeat(400)).len(), 255);
    assert!(team_do_tag(&TeamId::first()).len() < 255);
}
