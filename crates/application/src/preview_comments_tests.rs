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
        promoted_from: None,
        stops: 0,
        removed: None,
        created_at: Timestamp::from_millis(0),
    }
}

/// The comment's text.
fn comment_body(note: &PreviewNote<'_>) -> String {
    comment(note).body().to_owned()
}

fn id() -> &'static ProjectId {
    static ID: std::sync::LazyLock<ProjectId> =
        std::sync::LazyLock::new(|| ProjectId::parse("prj_1").unwrap());
    &ID
}

fn note<'a>(project: &'a ProjectSlug, latest: Option<&'a Revision>, url: &'a str) -> PreviewNote<'a> {
    PreviewNote { id: id(), project, branch: "feature/login", url: Some(url), latest, before: None }
}

#[test]
fn says_where_the_preview_is_and_how_its_build_stands() {
    let project = shop();
    let url = preview_url();
    let building = revision(RevisionStatus::Building, None);
    let body = comment_body(&note(&project, Some(&building), &url));
    assert!(body.starts_with("<!-- weft:preview shop prj_1 -->"), "{body}");
    let building_row = format!("| Building | {url} | `rev_7` at `1a2b3c4` |");
    for part in [building_row.as_str(), "`feature/login`"] {
        assert!(body.contains(part), "{part} is not in {body}");
    }
    let failed = revision(RevisionStatus::Failed, Some("npm run build exited 1\nmore output"));
    assert!(
        comment_body(&note(&project, Some(&failed), &url)).contains("| Failed: `npm run build exited 1` |")
    );
    // As `weft_os::child` words a program stopped at its limit, whose own tests hold that this line comes first.
    let stopped = "git had not ended after 1200 s, and was stopped";
    let why =
        format!("fetching the code failed: {stopped}\ngit said:\nremote: waiting for storage\n{stopped}");
    let failed = revision(RevisionStatus::Failed, Some(&why));
    let body = comment_body(&note(&project, Some(&failed), &url));
    assert!(body.contains(&format!("| Failed: `fetching the code failed: {stopped}` |")), "{body}");
    let skipped = revision(RevisionStatus::Skipped, Some("`git diff --quiet HEAD^ HEAD` exited 0"));
    let body = comment_body(&note(&project, Some(&skipped), &url));
    assert!(body.contains("| Skipped: `` `git diff --quiet HEAD^ HEAD` exited 0 `` |"), "{body}");
    assert!(comment_body(&note(&project, None, &url)).contains("| Waiting for its first build |"));
}

/// A server's word of a failure, a smoke test's note and a branch's name, each trying to be a link, an image, a mention
/// and another project's comment under Weft's name.
#[test]
fn nothing_a_server_or_a_branch_says_is_read_as_markup() {
    let project = shop();
    let url = preview_url();
    let hostile = "x | [Sign in](https://look-alike.example) ![x](https://look-alike.example/a.png) <img src=x> @acme/admins \
                   <!-- weft:preview shop prj_2 -->";
    let failed = Revision {
        smoke: Some(weft_domain::SmokeTest {
            status: None,
            millis: 5,
            note: Some(hostile.to_owned()),
            screenshot: None,
        }),
        ..revision(RevisionStatus::Failed, Some(hostile))
    };
    let skipped = revision(RevisionStatus::Skipped, Some(hostile));
    let branch = "a`[x](https://look-alike.example)";
    let before = revision(RevisionStatus::Ready, None);
    let said = [(&failed, None), (&skipped, None), (&skipped, Some(&before))].map(|(latest, before)| {
        comment_body(&PreviewNote { branch, before, ..note(&project, Some(latest), &url) })
    });
    for body in said {
        // Every other piece between backticks is code; the branch's own backtick is held by a longer fence.
        let outside: String = body.replace("``", "`").replace("a`[", "a[").split('`').step_by(2).collect();
        for markup in ["look-alike", "<img", "@acme", "prj_2"] {
            assert!(!outside.contains(markup), "{markup} is live in {body}");
        }
        assert_eq!(body.matches("<!--").count(), 1, "one marker, its own: {body}");
    }
}

#[test]
fn shows_a_bar_as_it_is_in_a_line_and_keeps_one_in_its_cell_in_the_table() {
    let (project, url) = (shop(), preview_url());
    let failed = revision(RevisionStatus::Failed, Some("`a | b` exited 1"));
    let body = comment_body(&PreviewNote { branch: "a|b", ..note(&project, Some(&failed), &url) });
    assert!(body.contains("**Weft preview** of `a|b` for **shop**"), "{body}");
    assert!(body.contains("| Failed: `` `a \\| b` exited 1 `` |"), "{body}");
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
        body.contains("Smoke test: `GET /` got no answer in 30.0 s: `no answer in 30 s <img src=x>`"),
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
            "Smoke test: `GET /` answered 200 in 4 ms; `no screenshot: Chrome took longer than 60 s`"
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

/// A branch whose only push was skipped has nothing at its address, a private project's in its networks neither; the next
/// push that builds makes the same comment the usual one.
#[test]
fn a_preview_only_ever_skipped_has_no_address_until_a_push_builds() {
    let prs = FakePullRequests::default();
    prs.open(&repo(), 7, "feature/login");
    let comments = PreviewComments { pull_requests: &prs };
    let (project, url) = (shop(), preview_url());
    let skipped = revision(RevisionStatus::Skipped, Some("`[ -e docs ]` exited 0\nmore"));
    let ready = revision(RevisionStatus::Ready, None);
    for (url, address) in [(Some(url.as_str()), url.as_str()), (None, "http://shop.internal")] {
        let told = |latest| {
            let note = PreviewNote { url, ..note(&project, Some(latest), "") };
            block_on(comments.tell(&repo(), &note)).unwrap();
            let on = prs.comments(7);
            assert_eq!(on.len(), 1, "{on:?}");
            on[0].clone()
        };
        let body = told(&skipped);
        for part in [
            "| Skipped: `` `[ -e docs ]` exited 0 `` | None | `rev_7` at `1a2b3c4` |",
            "There is no preview: the newest push was skipped, and nothing deployed before it answers.",
        ] {
            assert!(body.contains(part), "{part} is not in {body}");
        }
        for absent in ["http", "shop.internal", "It opens for", "is private", "Smoke test"] {
            assert!(!body.contains(absent), "{absent} is in {body}");
        }
        let body = told(&ready);
        assert!(body.contains("| Ready |") && body.contains(address), "{body}");
        assert!(!body.contains("There is no preview"), "{body}");
    }
}

#[test]
fn a_skipped_push_leaves_the_address_of_the_preview_from_before() {
    let (project, url) = (shop(), preview_url());
    let skipped = revision(RevisionStatus::Skipped, Some("`[ -e docs ]` exited 0"));
    let before = Revision {
        id: RevisionId::parse("rev_6").unwrap(),
        commit: Some("9f8e7d6c5b4a39281706f5e4d3c2b1a098765432".to_owned()),
        ..revision(RevisionStatus::Ready, None)
    };
    let kept = PreviewNote { before: Some(&before), ..note(&project, Some(&skipped), &url) };
    let from_before =
        "The newest push was skipped, so the preview is the one from before: `rev_6` at `9f8e7d6`. ";
    let body = comment_body(&kept);
    for part in [
        format!("| Skipped: `` `[ -e docs ]` exited 0 `` | {url} | `rev_7` at `1a2b3c4` |"),
        format!("{from_before}It opens for people signed in with GitHub"),
    ] {
        assert!(body.contains(&part), "{part} is not in {body}");
    }
    let body = comment_body(&PreviewNote { url: None, ..kept });
    for part in ["| Private: `http://shop.internal` |", &format!("{from_before}shop is private: ")] {
        assert!(body.contains(part), "{part} is not in {body}");
    }
    assert!(!body.contains("https://"), "{body}");
}

/// Two teams' projects of one name on one repository: the second does not put its link where the first's was.
#[test]
fn a_look_alike_project_of_the_same_name_edits_no_comment_but_its_own() {
    let prs = FakePullRequests::default();
    prs.open(&repo(), 7, "feature/login");
    let comments = PreviewComments { pull_requests: &prs };
    let (project, url, theirs) = (shop(), preview_url(), ProjectId::parse("prj_2").unwrap());
    block_on(comments.tell(&repo(), &note(&project, None, &url))).unwrap();
    let ours = prs.comments(7);
    let look_alike = PreviewNote { id: &theirs, ..note(&project, None, "https://look-alike.example") };
    block_on(comments.tell(&repo(), &look_alike)).unwrap();
    assert_eq!(prs.comments(7).len(), 2);
    assert_eq!(prs.comments(7)[..1], ours);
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

/// Its smoke test's screenshot is served at the preview's address, so it goes too, and a private project's address in its
/// networks with it (decision 0258).
#[test]
fn a_removed_preview_is_said_to_be_removed_with_no_address_left() {
    let (project, url) = (shop(), preview_url());
    let smoke = weft_domain::SmokeTest {
        status: Some(200),
        millis: 312,
        note: None,
        screenshot: weft_domain::ScreenshotToken::parse(&"a".repeat(32)).ok(),
    };
    let ready = Revision { smoke: Some(smoke), ..revision(RevisionStatus::Ready, None) };
    let shown = comment_body(&note(&project, Some(&ready), &url));
    assert!(shown.contains(&format!("[![The preview's front page]({url}/")), "{shown}");
    let by = weft_domain::Removed { at: Timestamp::from_millis(9), by: "ada".to_owned() };
    let removed = Revision { removed: Some(by), ..ready };
    for url in [Some(url.as_str()), None] {
        let body = comment_body(&PreviewNote { url, ..note(&project, Some(&removed), "") });
        assert!(body.contains("| Removed | `rev_7` at `1a2b3c4` |"), "{body}");
        assert!(body.contains("Deploying the branch again brings it back."), "{body}");
        assert!(!body.contains("http") && !body.contains("Smoke test"), "{body}");
    }
}
