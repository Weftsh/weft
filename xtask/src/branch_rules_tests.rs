//! `tools/branch-rules.sh`, the night's look at what GitHub asks before a merge (issue #635), over what GitHub answers.

use crate::test_programs::program;

/// GitHub's answer on December 25, 2026, whole.
const TODAY: &str = r#"[{"type":"deletion","ruleset_source_type":"Repository","ruleset_source":"Weftsh/weft","ruleset_id":30008776},{"type":"non_fast_forward","ruleset_source_type":"Repository","ruleset_source":"Weftsh/weft","ruleset_id":30008776},{"type":"pull_request","parameters":{"required_approving_review_count":0,"dismiss_stale_reviews_on_push":false,"required_reviewers":[],"require_code_owner_review":false,"dismissal_restriction":{"enabled":false,"allowed_actors":[]},"require_last_push_approval":false,"required_review_thread_resolution":false,"require_extra_approval_for_unattributed_changes":true,"allowed_merge_methods":["merge","squash","rebase"]},"ruleset_source_type":"Repository","ruleset_source":"Weftsh/weft","ruleset_id":30008776},{"type":"required_status_checks","parameters":{"strict_required_status_checks_policy":false,"do_not_enforce_on_create":false,"required_status_checks":[{"context":"gates"},{"context":"signed"},{"context":"factory"}]},"ruleset_source_type":"Repository","ruleset_source":"Weftsh/weft","ruleset_id":30008776}]"#;
const FACTORY: &str = r#",{"context":"factory"}"#;

/// A `gh` that knows one question. A function and not a program, which another test's fork could hold open.
const WITH_GH: &str = r#"
gh() {
  [ "$*" = "api repos/Weftsh/weft/rules/branches/main?per_page=100" ] || { echo "nobody expected gh $*" >&2; return 1; }
  printf %s "$ANSWER"
  return "$CODE"
}
. "$SCRIPT"
"#;

/// What the script says of `answer`, from a `gh` that ends with `code`, and whether it is content.
fn told(answer: &str, code: &str) -> (String, bool) {
    let ran = program("bash")
        .args(["-c", WITH_GH])
        .env("SCRIPT", concat!(env!("CARGO_MANIFEST_DIR"), "/../tools/branch-rules.sh"))
        .env("ANSWER", answer)
        .env("CODE", code)
        .output()
        .unwrap();
    (String::from_utf8([ran.stdout, ran.stderr].concat()).unwrap(), ran.status.success())
}

/// `TODAY` with `from` in it changed to `to`.
fn today_but(from: &str, to: &str) -> String {
    assert_eq!(TODAY.matches(from).count(), 1, "{from}");
    TODAY.replace(from, to)
}

#[test]
fn what_main_requires_today_is_enough() {
    let (said, ok) = told(TODAY, "0");
    assert!(ok, "{said}");
}

#[test]
fn a_check_more_than_the_script_names_is_no_fault() {
    let (said, ok) = told(&today_but(FACTORY, r#",{"context":"factory"},{"context":"walk"}"#), "0");
    assert!(ok, "{said}");
}

/// As it was until 23:53 UTC on December 23, 2026: #570 was merged without a test or a review verdict (#573).
#[test]
fn a_check_no_longer_required_is_named_alone_with_what_to_do() {
    let (said, ok) = told(&today_but(FACTORY, ""), "0");
    assert!(!ok);
    assert_eq!(
        said,
        "main no longer requires `factory`: in ruleset 'main: PR required, gates + signed + factory green', under \
         'Require status checks to pass', add `factory` from GitHub Actions. If it is no longer to be required, take \
         it out of tools/branch-rules.sh and write the decision.\n"
    );
}

/// A check whose name only begins like a required one does not stand in for it.
#[test]
fn a_check_of_another_name_is_not_the_one_asked_for() {
    let (said, ok) = told(&today_but(FACTORY, r#",{"context":"factory (not there yet)"}"#), "0");
    assert!(!ok && said.contains("requires `factory`") && said.lines().count() == 1, "{said}");
}

#[test]
fn a_rule_that_is_gone_is_named_alone_with_what_to_do() {
    for (rule, tick) in [
        ("deletion", "Restrict deletions"),
        ("non_fast_forward", "Block force pushes"),
        ("pull_request", "Require a pull request before merging"),
    ] {
        let gone = today_but(&format!(r#""type":"{rule}""#), r#""type":"creation""#);
        let (said, ok) = told(&gone, "0");
        assert!(!ok && said.lines().count() == 1, "{rule}: {said}");
        assert!(said.contains(&format!("turn on '{tick}'")), "{rule}: {said}");
    }
}

#[test]
fn no_rules_at_all_lack_every_one() {
    let (said, ok) = told("[]", "0");
    assert!(!ok);
    for lost in ["`gates`", "`signed`", "`factory`", "deletions", "force pushes", "pull request before"] {
        assert!(said.contains(lost), "{lost}: {said}");
    }
    assert_eq!(said.lines().count(), 6, "{said}");
}

#[test]
fn github_not_answering_is_neither_nothing_required_nor_all_well() {
    // `gh` prints GitHub's error where the answer goes. The rules may stand there whole, and it failed all the same.
    for answer in [r#"{"message":"Not Found","status":"404"}"#, "", TODAY] {
        let (said, ok) = told(answer, "1");
        assert!(!ok && said.contains("GitHub did not answer"), "{answer}: {said}");
        assert!(!said.contains("no longer"), "{answer}: {said}");
    }
}

#[test]
fn an_answer_that_is_no_list_of_rules_is_neither_nothing_required_nor_all_well() {
    let no_checks = today_but("\"required_status_checks\":[", "\"checks\":[");
    let no_type = today_but("\"type\":\"deletion\",", "");
    for answer in ["", "null", "<html>", r#"{"message":"Not Found"}"#, "[1]", &no_checks, &no_type] {
        let (said, ok) = told(answer, "0");
        assert!(!ok && said.contains("no list of rules"), "{answer}: {said}");
        assert!(!said.contains("no longer"), "{answer}: {said}");
    }
}
