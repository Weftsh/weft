//! What a person reads says what happens today, not where our plan stands: the marketplace's page, its commands and the
//! changelog said that things would work once "Phase 2" had landed, which means nothing outside this repo.

use std::path::Path;

pub(super) fn shape(root: &Path, files: &[String]) -> Vec<String> {
    let mut problems = Vec::new();
    for file in files.iter().filter(|file| read_by_people(file)) {
        let Ok(text) = std::fs::read_to_string(root.join(file)) else { continue };
        problems.extend(text.lines().enumerate().filter(|(_, line)| names_a_phase(line)).map(|(at, _)| {
            format!(
                "{file}:{}: \"Phase\" and a number is this repo's plan: say what happens today, and what does not yet",
                at + 1
            )
        }));
    }
    problems
}

/// Pages, commands, the contract's summaries, the guides and the changelog. Decisions are the plan's own record.
fn read_by_people(file: &str) -> bool {
    let code = file.starts_with("bins/cli/src/")
        || file.starts_with("crates/contracts/src/")
        || (file.starts_with("web/") && file.contains("/src/"));
    let guide = file.starts_with("docs/") && file.ends_with(".md") && file.matches('/').count() == 1;
    code || guide || file.starts_with("skills/") || file == "README.md" || file == "CHANGELOG.md"
}

fn names_a_phase(line: &str) -> bool {
    line.split("Phase ").skip(1).any(|after| after.starts_with(|next: char| next.is_ascii_digit()))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn finds_what_the_dashboard_and_the_cli_said() {
        let page = "Nothing to provision yet. Self-Hosted Neon and the rest of the catalog are Coming soon until Phase 2.";
        assert!(names_a_phase(page));
        assert!(names_a_phase("        /// Catalog id, such as neon once Phase 2 marks it Available"));
        assert!(!names_a_phase("The release phase runs before the switch. Phase out the old key. PHASES[2]"));
    }

    #[test]
    fn reads_what_people_do_and_leaves_the_plan_to_its_decisions() {
        for file in ["CHANGELOG.md", "web/dashboard/src/a.tsx", "bins/cli/src/args.rs", "docs/guide.md"] {
            assert!(read_by_people(file), "{file}");
        }
        for file in
            ["docs/decisions/0214-marketplace-foundation.md", "specs/features/timed.feature", "CLAUDE.md"]
        {
            assert!(!read_by_people(file), "{file}");
        }
    }
}
