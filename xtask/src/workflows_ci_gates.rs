//! CI's required `gates` aggregator must watch every parallel leg (decision 0208).

/// CI's required `gates` job must watch every other job (decision 0208).
pub(crate) fn ci_gates_problems(text: &str) -> Vec<(usize, String)> {
    let jobs = super::jobs(text);
    let Some(gates) = jobs.iter().find(|j| j.name == "gates") else {
        return vec![(
            1,
            "ci.yml has no `gates` job: the required aggregator is missing (decision 0208)".into(),
        )];
    };
    let mut found = Vec::new();
    let if_ok =
        gates.if_condition.as_deref().is_some_and(|c| c.contains("always()") && c.contains("!cancelled()"));
    if !if_ok {
        found.push((
            gates.line,
            "gates must set `if: always() && !cancelled()` so a skipped optional leg never skips the \
             required aggregator (decision 0208)"
                .into(),
        ));
    }
    for job in jobs.iter().filter(|j| j.name != "gates") {
        if !gates.needs.iter().any(|n| n == &job.name) {
            found.push((
                gates.line,
                format!(
                    "gates.needs is missing `{}`: every CI job must appear there so a new parallel leg \
                     cannot bypass the required check (decision 0208)",
                    job.name
                ),
            ));
        }
        let needle = format!("needs.{}.result", job.name);
        if !gates.body.contains(&needle) {
            found.push((
                gates.line,
                format!(
                    "gates does not check `needs.{}.result`: every CI job's result must be judged so a \
                     red parallel leg cannot stay green (decision 0208)",
                    job.name
                ),
            ));
        }
    }
    found
}
