use weft_adapter_fakes::FakePullRequests;
use weft_domain::{BranchLabel, ProjectId, RevisionId, Timestamp, preview_host, project_scope};
use weft_testkit::block_on;

use super::*;

fn shop() -> ProjectSlug {
    ProjectSlug::parse("shop").unwrap()
}

fn repo() -> RepoRef {
    RepoRef::parse("acme/shop").unwrap()
}

fn preview_url() -> String {
    let id = ProjectId::parse("prj_1").unwrap();
    format!(
        "https://{}",
        preview_host(
            &BranchLabel::from_branch("feature/login"),
            &shop(),
            &project_scope(&id),
            "preview.test",
        )
    )
}

fn revision(status: RevisionStatus, failure: Option<&str>) -> Revision {
    Revision {
        id: RevisionId::parse("rev_7").unwrap(),
        project: ProjectId::parse("prj_1").unwrap(),
        branch: "feature/login".to_owned(),
        environment: weft_domain::EnvTarget::Preview,
        commit: Some("1a2b3c4d5e6f708192a3b4c5d6e7f8091a2b3c4d".to_owned()),
        commit_message: None,
        status,
        failure: failure.map(str::to_owned),
        warnings: Vec::new(),
        running: None,
        smoke: None,
        github: None,
        created_at: Timestamp::from_millis(0),
    }
}

fn note<'a>(project: &'a ProjectSlug, latest: Option<&'a Revision>, url: &'a str) -> PreviewNote<'a> {
    PreviewNote { project, branch: "feature/login", url: Some(url), latest }
}

#[test]
fn says_where_the_preview_is_and_how_its_build_stands() {
    let project = shop();
    let url = preview_url();
    let building = revision(RevisionStatus::Building, None);
    let body = comment_body(&note(&project, Some(&building), &url));
    assert!(body.starts_with("<!-- weft:preview shop -->"), "{body}");
    let building_row = format!("| Building | {url} | `rev_7` at `1a2b3c4` |");
    for part in [building_row.as_str(), "`feature/login`"] {
        assert!(body.contains(part), "{part} is not in {body}");
    }
    let failed = revision(RevisionStatus::Failed, Some("npm run build exited 1\nmore output"));
    assert!(
        comment_body(&note(&project, Some(&failed), &url)).contains("| Failed: npm run build exited 1 |")
    );
    let skipped = revision(RevisionStatus::Skipped, Some("`git diff --quiet HEAD^ HEAD` exited 0"));
    let body = comment_body(&note(&project, Some(&skipped), &url));
    assert!(body.contains("| Skipped: `git diff --quiet HEAD^ HEAD` exited 0 |"), "{body}");
    assert!(comment_body(&note(&project, None, &url)).contains("| Waiting for its first build |"));
}

#[test]
fn shows_how_the_preview_answered_its_smoke_test_and_what_it_showed() {
    let project = shop();
    let url = preview_url();
    let token = "0123456789abcdef0123456789abcdef";
    let tested = Revision {
        smoke: Some(weft_domain::SmokeTest {
            status: Some(200),
            millis: 312,
            note: None,
            screenshot: Some(weft_domain::ScreenshotToken::parse(token).unwrap()),
        }),
        ..revision(RevisionStatus::Ready, None)
    };
    let body = comment_body(&note(&project, Some(&tested), &url));
    let picture = format!("[![The preview's front page]({url}/_weft/screenshots/{token}.png)]({url})");
    for part in ["Smoke test: `GET /` answered 200 in 312 ms", picture.as_str()] {
        assert!(body.contains(part), "{part} is not in {body}");
    }
    // One that got no answer says why, with no picture; one that is yet to come says nothing.
    let unanswered = Revision {
        smoke: Some(weft_domain::SmokeTest {
            status: None,
            millis: 30_000,
            note: Some("no answer in 30 s <img src=x>".to_owned()),
            screenshot: None,
        }),
        ..revision(RevisionStatus::Ready, None)
    };
    let body = comment_body(&note(&project, Some(&unanswered), &url));
    assert!(
        body.contains("Smoke test: `GET /` got no answer in 30.0 s: no answer in 30 s &lt;img src=x&gt;"),
        "{body}"
    );
    assert!(!body.contains("_weft/screenshots"), "{body}");
    // One that answered with no screenshot says why there is none.
    let unpictured = Revision {
        smoke: Some(weft_domain::SmokeTest {
            status: Some(200),
            millis: 4,
            note: Some("no screenshot: Chrome took longer than 60 s".to_owned()),
            screenshot: None,
        }),
        ..revision(RevisionStatus::Ready, None)
    };
    let body = comment_body(&note(&project, Some(&unpictured), &url));
    assert!(
        body.contains(
            "Smoke test: `GET /` answered 200 in 4 ms; no screenshot: Chrome took longer than 60 s"
        ),
        "{body}"
    );
    assert!(
        !comment_body(&note(&project, Some(&revision(RevisionStatus::Ready, None)), &url))
            .contains("Smoke test")
    );
}

#[test]
fn a_private_projects_comment_names_the_address_its_networks_reach_and_no_public_one() {
    let project = shop();
    let url = preview_url();
    let tested = Revision {
        smoke: Some(weft_domain::SmokeTest {
            status: Some(200),
            millis: 9,
            note: None,
            screenshot: Some(
                weft_domain::ScreenshotToken::parse("0123456789abcdef0123456789abcdef").unwrap(),
            ),
        }),
        ..revision(RevisionStatus::Ready, None)
    };
    let body = comment_body(&PreviewNote { url: None, ..note(&project, Some(&tested), &url) });
    for part in [
        "| Ready | Private: `http://shop.internal` | `rev_7` at `1a2b3c4` |",
        "Smoke test: `GET /` answered 200 in 9 ms",
        "shop is private: it has no public address, and only this branch's previews of the projects in its networks \
         reach it, at `http://shop.internal`. Its logs: `weft logs shop`.",
    ] {
        assert!(body.contains(part), "{part} is not in {body}");
    }
    // No link a reader could follow: the preview's names answer no visitor, its screenshot's among them.
    for absent in ["https://", "_weft/screenshots", "signed in with GitHub"] {
        assert!(!body.contains(absent), "{absent} is in {body}");
    }
}

#[test]
fn comments_once_on_each_open_pull_request_of_the_branch_and_edits_it_after() {
    let prs = FakePullRequests::default();
    prs.open(&repo(), 7, "feature/login");
    prs.open(&repo(), 8, "feature/login");
    prs.open(&repo(), 9, "other");
    let comments = PreviewComments { pull_requests: &prs };
    let project = shop();
    let url = preview_url();
    let building = revision(RevisionStatus::Building, None);
    let ready = revision(RevisionStatus::Ready, None);
    assert_eq!(block_on(comments.tell(&repo(), &note(&project, Some(&building), &url))), Ok(2));
    assert_eq!(block_on(comments.tell(&repo(), &note(&project, Some(&ready), &url))), Ok(2));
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
    let url = preview_url();
    block_on(comments.tell(&repo(), &note(&web, None, &url))).unwrap();
    block_on(comments.tell(&repo(), &note(&docs, None, &url))).unwrap();
    assert_eq!(prs.comments(7).len(), 2);
}
