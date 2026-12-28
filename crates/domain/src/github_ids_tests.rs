use super::*;
use crate::alias::RevisionStatus;
use crate::ids::RevisionId;

fn revision(id: &str, branch: &str, commit: Option<&str>, at: u64, github: Option<GitHubIds>) -> Revision {
    Revision {
        id: RevisionId::parse(id).unwrap(),
        project: crate::ids::ProjectId::parse("prj_1").unwrap(),
        branch: branch.to_owned(),
        environment: crate::env::EnvTarget::Production,
        commit: commit.map(ToOwned::to_owned),
        commit_message: None,
        status: RevisionStatus::Ready,
        failure: None,
        warnings: Vec::new(),
        running: None,
        smoke: None,
        github,
        promoted_from: None,
        stops: 0,
        removed: None,
        created_at: crate::time::Timestamp::from_millis(at),
    }
}

fn ids(repo: u64, author: &str, pull_request: Option<u64>) -> GitHubIds {
    GitHubIds::new(Some(repo), Some(author), pull_request)
}

#[test]
fn keeps_a_login_only_in_the_shape_github_gives_one() {
    for login in ["ada", "Ada-Lovelace", "a1", "dependabot[bot]", &"a".repeat(39)] {
        assert_eq!(ids(1, login, None).author(), Some(login), "{login}");
    }
    for login in [
        "",
        "-ada",
        "ada-",
        "ada lovelace",
        "ada;rm -rf",
        "ädä",
        "[bot]",
        "ada\n",
        " ada",
        "@ada",
        "a--b",
        &"a".repeat(40),
    ] {
        assert_eq!(ids(1, login, None).author(), None, "{login:?}");
    }
    assert_eq!(
        GitHubIds::new(Some(7), None, Some(3)),
        GitHubIds { repo: Some(7), author: None, pull_request: Some(3) }
    );
}

#[test]
fn is_read_back_held_as_it_was_written() {
    let written = serde_json::to_value(ids(117_716_146, "ada", Some(7))).unwrap();
    assert_eq!(written, serde_json::json!({ "repo": 117_716_146, "author": "ada", "pull_request": 7 }));
    assert_eq!(serde_json::from_value::<GitHubIds>(written).unwrap(), ids(117_716_146, "ada", Some(7)));
    let forged = serde_json::json!({ "repo": 1, "author": "ada\" ; echo" });
    assert_eq!(serde_json::from_value::<GitHubIds>(forged).unwrap(), GitHubIds::new(Some(1), None, None));
    assert_eq!(serde_json::to_value(GitHubIds::default()).unwrap(), serde_json::json!({}));
}

#[test]
fn a_deploy_of_a_pushed_commit_keeps_what_its_newest_push_said() {
    let revisions = [
        revision("rev_1", "main", Some("aaa"), 1, Some(ids(9, "ada", None))),
        revision("rev_2", "main", Some("aaa"), 2, Some(ids(9, "grace", Some(4)))),
        revision("rev_3", "other", Some("aaa"), 3, Some(ids(9, "linus", Some(5)))),
        revision("rev_4", "main", Some("bbb"), 4, Some(ids(9, "ken", None))),
    ];
    assert_eq!(GitHubIds::kept(&revisions, "main", Some("aaa")), Some(ids(9, "grace", Some(4))));
}

#[test]
fn a_deploy_of_anything_else_keeps_only_the_repositorys_id() {
    let revisions = [
        revision("rev_1", "main", Some("aaa"), 1, Some(ids(9, "ada", Some(4)))),
        revision("rev_2", "main", Some("bbb"), 2, Some(GitHubIds::default())),
        revision("rev_3", "main", Some("ccc"), 3, None),
    ];
    let repo_only = Some(GitHubIds::new(Some(9), None, None));
    assert_eq!(GitHubIds::kept(&revisions, "main", None), repo_only);
    assert_eq!(GitHubIds::kept(&revisions, "main", Some("ccc")), repo_only);
    assert_eq!(GitHubIds::kept(&revisions, "other", Some("aaa")), repo_only);
}

#[test]
fn a_project_github_never_spoke_of_keeps_nothing() {
    let revisions = [revision("rev_1", "main", Some("aaa"), 1, None)];
    assert_eq!(GitHubIds::kept(&revisions, "main", Some("aaa")), None);
    assert_eq!(GitHubIds::kept(&[], "main", None), None);
}
