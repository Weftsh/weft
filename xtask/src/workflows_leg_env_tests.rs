//! A leg's step whose `env` stands behind a comment: a comment ends no step, wherever it is set.

use super::super::jobs;
use super::*;
use crate::own_tree::file;

const RUN: &str = "        run: cargo xtask ci ";

/// CI's own workflow, with `above` over the `run` of each leg in turn, in a step of its own: the leg, and what is said.
fn said(above: &str) -> Vec<(String, Vec<String>)> {
    let text = std::fs::read_to_string(file(".github/workflows/ci.yml")).unwrap();
    let legs = jobs(&text).into_iter().filter(|job| job.body.contains(RUN)).map(|job| job.name);
    let said: Vec<_> = legs
        .map(|leg| {
            let (before, job) = text.split_once(&format!("\n  {leg}:\n")).unwrap();
            let job = job.replacen(RUN, &format!("        run: a\n      - name: b\n{above}{RUN}"), 1);
            let text = format!("{before}\n  {leg}:\n{job}");
            let said = problems(&text, &jobs(&text)).into_iter().map(|(_, problem)| problem).collect();
            (leg, said)
        })
        .collect();
    assert!(!said.is_empty(), "no leg runs `cargo xtask ci`");
    said
}

/// What stood below the comment read as not there, and the leg passed with whatever base that text gives (#2371).
#[test]
fn refuses_a_leg_whose_step_takes_its_env_from_a_text_below_a_comment() {
    let env = "        env: ${{ fromJSON(vars.LEG) }}\n";
    for comment in ["", "# Why.\n", "      # Why.\n", "    # Why.\n\n", "        # Why.\n"] {
        for (leg, said) in said(&format!("{comment}{env}")) {
            assert!(
                matches!(&said[..], [one] if one.starts_with(&format!("`{leg}` does not run"))),
                "{leg}, {comment:?}: {said:?}"
            );
        }
    }
}

#[test]
fn takes_a_comment_in_a_leg_that_is_otherwise_right() {
    for above in [
        "# Why.\n",
        "      # env: { BASE: main }\n",
        "# Why.\n        env:\n          A: b\n",
        "        env:\n# Why.\n          # BASE: main\n          A: \"b # c\"\n",
    ] {
        for (leg, said) in said(above) {
            assert_eq!(said, Vec::<String>::new(), "{leg}, {above:?}");
        }
    }
}
