use super::*;

fn project(id: &str) -> ProjectId {
    ProjectId::parse(id).unwrap()
}

fn person(login: &str, orgs: &[&str], teams: &[&str], team_member: bool) -> Visitor {
    Visitor::GitHub(GitHubIdentity {
        login: login.to_owned(),
        orgs: orgs.iter().map(|s| (*s).to_owned()).collect(),
        teams: teams.iter().map(|s| (*s).to_owned()).collect(),
        team_member,
    })
}

fn preview(policy: &AccessPolicy, visitor: &Visitor) -> Decision {
    decide(policy, &project("p1"), Environment::Preview, visitor, Timestamp::from_millis(1_000))
}

#[test]
fn lets_team_members_into_previews_by_default() {
    assert_eq!(
        preview(&AccessPolicy::default(), &person("ada", &[], &[], true)),
        Decision::Allow(AllowedBy::TeamMember)
    );
}

#[test]
fn sends_an_anonymous_visitor_to_sign_in() {
    assert_eq!(preview(&AccessPolicy::default(), &Visitor::Anonymous), Decision::SignIn);
}

#[test]
fn refuses_a_preview_for_someone_outside_the_org() {
    let policy = AccessPolicy { github_orgs: ["acme".to_owned()].into(), ..AccessPolicy::default() };
    assert_eq!(
        preview(&policy, &person("eve", &["evilcorp"], &[], false)),
        Decision::Deny(Denied::NotAllowed)
    );
    assert_eq!(
        preview(&policy, &person("bob", &["Acme"], &[], false)),
        Decision::Allow(AllowedBy::GitHubOrg)
    );
}

#[test]
fn admits_named_users_and_team_members_of_github_teams() {
    let policy = AccessPolicy {
        team_members: false,
        github_users: ["client-carol".to_owned()].into(),
        github_teams: ["acme/design".to_owned()].into(),
        ..AccessPolicy::default()
    };
    assert_eq!(
        preview(&policy, &person("Client-Carol", &[], &[], false)),
        Decision::Allow(AllowedBy::NamedUser)
    );
    assert_eq!(
        preview(&policy, &person("dan", &[], &["acme/design"], false)),
        Decision::Allow(AllowedBy::GitHubTeam)
    );
    assert_eq!(preview(&policy, &person("ada", &[], &[], true)), Decision::Deny(Denied::NotAllowed));
}

#[test]
fn honours_a_share_link_only_while_it_lasts_and_only_for_its_project() {
    let policy = AccessPolicy { share_links: true, ..AccessPolicy::default() };
    let link = |id: &str, expires| Visitor::ShareLink {
        project: project(id),
        expires_at: Timestamp::from_millis(expires),
        id: None,
    };
    assert_eq!(preview(&policy, &link("p1", 2_000)), Decision::Allow(AllowedBy::ShareLink));
    assert_eq!(preview(&policy, &link("p1", 1_000)), Decision::Deny(Denied::LinkExpired));
    assert_eq!(preview(&policy, &link("p2", 2_000)), Decision::Deny(Denied::WrongProject));
    assert_eq!(preview(&AccessPolicy::default(), &link("p1", 2_000)), Decision::Deny(Denied::ShareLinksOff));
}

#[test]
fn refuses_a_revoked_share_link_and_lets_the_projects_others_in() {
    let revoked: BTreeSet<String> = ["shl_gone".to_owned()].into();
    let policy = AccessPolicy { share_links: true, revoked_links: revoked, ..AccessPolicy::default() };
    let link = |of: &str, id: Option<&str>| Visitor::ShareLink {
        project: project(of),
        expires_at: Timestamp::from_millis(2_000),
        id: id.map(str::to_owned),
    };
    assert_eq!(preview(&policy, &link("p1", Some("shl_gone"))), Decision::Deny(Denied::LinkRevoked));
    assert_eq!(preview(&policy, &link("p1", Some("shl_kept"))), Decision::Allow(AllowedBy::ShareLink));
    assert_eq!(
        preview(&policy, &link("p1", None)),
        Decision::Allow(AllowedBy::ShareLink),
        "a link made before links had ids is judged by its end alone"
    );
    assert_eq!(
        preview(&policy, &link("p2", Some("shl_gone"))),
        Decision::Deny(Denied::WrongProject),
        "another project's link is never this one's, whatever its id"
    );
    let off = AccessPolicy { share_links: false, ..policy };
    assert_eq!(preview(&off, &link("p1", Some("shl_kept"))), Decision::Deny(Denied::ShareLinksOff));
}

#[test]
fn keeps_a_previews_token_out_of_production() {
    let policy = AccessPolicy { bypass_tokens: true, protect_production: true, ..AccessPolicy::default() };
    let token = Visitor::BypassToken { project: project("p1"), scope: TokenScope::Previews };
    let now = Timestamp::from_millis(0);
    assert_eq!(
        decide(&policy, &project("p1"), Environment::Preview, &token, now),
        Decision::Allow(AllowedBy::BypassToken)
    );
    assert_eq!(
        decide(&policy, &project("p1"), Environment::Production, &token, now),
        Decision::Deny(Denied::OutOfScope)
    );
}

#[test]
fn leaves_production_public_unless_the_project_protects_it() {
    let now = Timestamp::from_millis(0);
    let open = AccessPolicy::default();
    let closed = AccessPolicy { protect_production: true, ..AccessPolicy::default() };
    assert_eq!(
        decide(&open, &project("p1"), Environment::Production, &Visitor::Anonymous, now),
        Decision::Allow(AllowedBy::Unprotected)
    );
    assert_eq!(
        decide(&closed, &project("p1"), Environment::Production, &Visitor::Anonymous, now),
        Decision::SignIn
    );
}
