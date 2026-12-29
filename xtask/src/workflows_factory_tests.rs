//! The check `factory` in whichever order GitHub starts the runs of two labels (decision 0242): a run whose event does
//! not have `review-pass` asks for the labels as they are now. specs/tla/FactoryCheck.tla has why.

use std::os::unix::fs::PermissionsExt;

use super::{Job, jobs};
use crate::temp_folder::TempFolder;
use crate::test_programs::program;

const FACTORY: &str = include_str!("../../.github/workflows/factory.yml");

/// GitHub's answer, through jq as `gh` does it, or none.
const GH: &str = r#"#!/usr/bin/env bash
printf '%s\n' "$*" >> asked
[ -e answer ] || { echo '{"message": "Bad gateway"}'; echo 'gh: Bad gateway (HTTP 502)' >&2; exit 1; }
[ "$3" = --jq ] || exit 2
jq -r "$4" answer
"#;

fn job(name: &str) -> Job {
    jobs(FACTORY).into_iter().find(|job| job.name == name).expect(name)
}

/// What a key of a job or of its `env` says, on its line or folded below it, in one line.
fn said(body: &str, key: &str) -> Option<String> {
    let mut lines = body.lines().skip_while(|line| !line.trim_start().starts_with(&format!("{key}:")));
    let first = lines.next()?;
    let indent = |line: &str| line.len() - line.trim_start().len();
    let value = first.trim_start().strip_prefix(key)?.strip_prefix(':')?.trim();
    if value != ">-" {
        return Some(value.to_owned());
    }
    let below = lines.take_while(|line| indent(line) > indent(first)).map(str::trim);
    Some(below.collect::<Vec<_>>().join(" "))
}

fn between<'a>(text: &'a str, before: &str, after: &str) -> &'a str {
    text.strip_prefix(before).and_then(|rest| rest.strip_suffix(after)).unwrap_or_else(|| panic!("{text}"))
}

#[test]
fn the_name_and_the_steps_ask_the_same_and_only_a_run_that_does_not_know_asks_github() {
    let (look, gate) = (job("look"), job("gate"));
    let name = said(&gate.body, "name").unwrap();
    let through = said(&gate.body, "THROUGH").unwrap();
    let asked = between(&through, "${{ ", " }}");
    assert_eq!(between(&name, "${{ (", ") && 'factory' || 'factory (not there yet)' }}"), asked);
    let event = between(asked, "", " || needs.look.outputs.through == 'true'");
    assert_eq!(
        event,
        "contains(github.event.pull_request.labels.*.name, 'review-pass') || github.event.label.name == 'review-pass'"
    );
    assert_eq!(said(&look.body, "if").unwrap(), format!("${{{{ !({event}) }}}}"));
    assert!(
        look.body.contains("through: ${{ steps.now.outputs.through }}") && look.body.contains("- id: now")
    );
    for step in gate.body.split("\n      - ").skip(1) {
        assert!(
            step.contains("\n        if: env.THROUGH == 'true'"),
            "it runs before the label is on: {step}"
        );
    }
}

/// GitHub takes a required check that was skipped for one that passed.
#[test]
fn no_job_that_can_be_left_out_is_called_factory() {
    let gate = job("gate");
    assert_eq!(gate.needs, ["look"]);
    assert_eq!(
        gate.if_condition.as_deref(),
        Some("${{ always() }}"),
        "a job it needs is left out, or it is cancelled"
    );
    let dir = crate::own_tree::file(".github/workflows");
    for file in std::fs::read_dir(dir).unwrap().map(|entry| entry.unwrap().path()) {
        for job in jobs(&std::fs::read_to_string(&file).unwrap()) {
            let name = said(job.body.split("    steps:").next().unwrap(), "name").unwrap_or(job.name.clone());
            let gate = file.ends_with("factory.yml") && job.name == "gate";
            assert!(gate || !name.contains("factory"), "{}: {name}", file.display());
        }
    }
}

/// The step that asks, with GitHub's answer: whether it went well, what it asked, and what it handed on.
fn look(answer: Option<&str>) -> (bool, String, String) {
    let dir = TempFolder::new("factory-look");
    let at = |file: &str| dir.join(file);
    std::fs::write(at("gh"), GH).unwrap();
    std::fs::set_permissions(at("gh"), std::fs::Permissions::from_mode(0o755)).unwrap();
    if let Some(answer) = answer {
        std::fs::write(at("answer"), answer).unwrap();
    }
    let out = program("bash")
        .args(["-eo", "pipefail", "-c", job("look").steps[0].run.as_deref().unwrap()])
        .current_dir(&*dir)
        .env("PATH", format!("{}:{}", dir.display(), std::env::var("PATH").unwrap()))
        .env("GITHUB_REPOSITORY", "Weftsh/weft")
        .env("NUMBER", "2153")
        .env("GITHUB_OUTPUT", at("outputs"))
        .output()
        .unwrap();
    let read = |file: &str| std::fs::read_to_string(at(file)).unwrap_or_default();
    (out.status.success(), read("asked"), read("outputs"))
}

#[test]
fn a_run_from_before_the_label_goes_by_the_labels_as_they_are_now() {
    let (ok, asked, handed_on) = look(Some(r#"[{"name": "bug"}, {"name": "review-pass"}]"#));
    assert!(ok && asked.starts_with("api repos/Weftsh/weft/issues/2153/labels?per_page=100 "), "{asked}");
    assert_eq!(handed_on, "through=true\n");
    for without in ["[]", r#"[{"name": "needs-qa"}, {"name": "no-review-pass"}]"#] {
        assert_eq!(look(Some(without)).2, "through=false\n", "{without}");
    }
}

/// The merger takes any red job for a CI that failed, and one that ran out of time for a red one.
#[test]
fn a_question_without_an_answer_hands_nothing_on_and_ends_no_job_red() {
    let (ok, _, handed_on) = look(None);
    assert!(!ok && handed_on.is_empty(), "{handed_on}");
    let look = job("look");
    assert!(look.steps.len() == 1 && look.steps[0].continue_on_error);
    let (of_the_job, of_the_step) = look.body.split_once("    steps:").unwrap();
    let minutes = |of: &str| said(of, "timeout-minutes").unwrap().parse::<u32>().unwrap();
    assert!(minutes(of_the_step) < minutes(of_the_job), "a job that runs out of time counts as cancelled");
}
