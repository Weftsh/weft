use weft_adapter_fakes::FakePullRequests;
use weft_domain::{ProjectId, RevisionId, Timestamp};
use weft_testkit::block_on;

use super::*;

fn shop() -> ProjectSlug {
    ProjectSlug::parse("shop").unwrap()
}

fn repo() -> RepoRef {
    RepoRef::parse("acme/shop").unwrap()
}

fn revision(status: RevisionStatus, failure: Option<&str>) -> Revision {
    Revision {
        id: RevisionId::parse("rev_7").unwrap(),
        project: ProjectId::parse("prj_1").unwrap(),
        branch: "feature/login".to_owned(),
        environment: weft_domain::EnvTarget::Preview,
        commit: Some("1a2b3c4d5e6f708192a3b4c5d6e7f8091a2b3c4d".to_owned()),
        status,
        failure: failure.map(str::to_owned),
        warnings: Vec::new(),
        running: None,
        created_at: Timestamp::from_millis(0),
    }
}

fn note<'a>(project: &'a ProjectSlug, latest: Option<&'a Revision>) -> PreviewNote<'a> {
    PreviewNote { project, branch: "feature/login", url: "https://feature-login--shop.preview.test", latest }
}

#[test]
fn says_where_the_preview_is_and_how_its_build_stands() {
    let project = shop();
    let building = revision(RevisionStatus::Building, None);
    let body = comment_body(&note(&project, Some(&building)));
    assert!(body.starts_with("<!-- weft:preview shop -->"), "{body}");
    for part in
        ["| Building | https://feature-login--shop.preview.test | `rev_7` at `1a2b3c4` |", "`feature/login`"]
    {
        assert!(body.contains(part), "{part} is not in {body}");
    }
    let failed = revision(RevisionStatus::Failed, Some("npm run build exited 1\nmore output"));
    assert!(comment_body(&note(&project, Some(&failed))).contains("| Failed: npm run build exited 1 |"));
    let skipped = revision(RevisionStatus::Skipped, Some("`git diff --quiet HEAD^ HEAD` exited 0"));
    let body = comment_body(&note(&project, Some(&skipped)));
    assert!(body.contains("| Skipped: `git diff --quiet HEAD^ HEAD` exited 0 |"), "{body}");
    assert!(comment_body(&note(&project, None)).contains("| Waiting for its first build |"));
}

#[test]
fn comments_once_on_each_open_pull_request_of_the_branch_and_edits_it_after() {
    let prs = FakePullRequests::default();
    prs.open(&repo(), 7, "feature/login");
    prs.open(&repo(), 8, "feature/login");
    prs.open(&repo(), 9, "other");
    let comments = PreviewComments { pull_requests: &prs };
    let project = shop();
    let building = revision(RevisionStatus::Building, None);
    let ready = revision(RevisionStatus::Ready, None);
    assert_eq!(block_on(comments.tell(&repo(), &note(&project, Some(&building)))), Ok(2));
    assert_eq!(block_on(comments.tell(&repo(), &note(&project, Some(&ready)))), Ok(2));
    for number in [7, 8] {
        let on = prs.comments(number);
        assert_eq!(on.len(), 1, "{on:?}");
        assert!(on[0].contains("| Ready |"), "{on:?}");
    }
    assert!(prs.comments(9).is_empty());
}

#[test]
fn gives_each_project_of_a_repository_its_own_comment() {
    let prs = FakePullRequests::default();
    prs.open(&repo(), 7, "feature/login");
    let comments = PreviewComments { pull_requests: &prs };
    let (web, docs) = (shop(), ProjectSlug::parse("docs").unwrap());
    block_on(comments.tell(&repo(), &note(&web, None))).unwrap();
    block_on(comments.tell(&repo(), &note(&docs, None))).unwrap();
    assert_eq!(prs.comments(7).len(), 2);
}
