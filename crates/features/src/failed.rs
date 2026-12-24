//! One line at the end of a run for each scenario that failed: where it stands, its name, the step, and the first line
//! of what the step said. All scenarios are one test, and what cucumber prints of a failure is spread over its output.

use std::collections::BTreeMap;
use std::sync::{Arc, Mutex};

use cucumber::event::{self, Cucumber, StepError};
use cucumber::gherkin::{Feature, Scenario, Step};
use cucumber::{Event, StatsWriter, World, Writer, WriterExt as _, cli, parser, writer};

use crate::only::Place;

/// How each line begins, and nothing else that a run prints: a program finds them by it.
const MARK: &str = "scenario-failed: ";

/// The scenarios that failed so far. Its clones share them.
#[derive(Debug, Clone, Default)]
pub(crate) struct Failed(Arc<Mutex<BTreeMap<Place, String>>>);

impl Failed {
    /// What cucumber prints by itself, with this listening beside it. `fail_on_skipped` goes around both, so a step
    /// with no definition arrives here as one that failed.
    pub(crate) fn beside_the_usual<W: World + std::fmt::Debug>(
        &self,
    ) -> impl StatsWriter<W, Cli: Default> + writer::Normalized + use<W> {
        writer::Basic::stdout().summarized().tee::<W, _>(self.clone().discard_stats_writes())
    }

    /// `scenario-failed: <file>:<line> <name> | <step> | <what it said>`, by file and line.
    pub(crate) fn lines(&self) -> Vec<String> {
        self.0.lock().unwrap().iter().map(|(place, why)| format!("{MARK}{place} {why}")).collect()
    }

    fn add(&self, feature: &Feature, scenario: &Scenario, step: &Step, error: &StepError) {
        let said = match error {
            StepError::Panic(said) => said
                .downcast_ref::<String>()
                .cloned()
                .or_else(|| said.downcast_ref::<&str>().map(|said| (*said).to_owned()))
                .unwrap_or_else(|| "it panicked with something that is no text".to_owned()),
            StepError::NotFound | StepError::AmbiguousMatch(_) => error.to_string(),
        };
        let first = said.lines().find(|line| !line.trim().is_empty()).unwrap_or_default().trim();
        let why = format!("{} | {} {} | {first}", scenario.name, step.keyword.trim(), step.value);
        self.0.lock().unwrap().insert(Place::of(feature, scenario), why);
    }
}

impl writer::Normalized for Failed {}

impl<W: World> Writer<W> for Failed {
    type Cli = cli::Empty;

    async fn handle_event(&mut self, event: parser::Result<Event<Cucumber<W>>>, _: &cli::Empty) {
        // A file that does not parse has no scenario to name: the run fails for it by itself.
        let Ok(Cucumber::Feature(feature, event)) = event.map(|event| event.value) else { return };
        let (event::Feature::Scenario(scenario, event)
        | event::Feature::Rule(_, event::Rule::Scenario(scenario, event))) = event
        else {
            return;
        };
        if let event::Scenario::Background(step, event::Step::Failed(_, _, _, error))
        | event::Scenario::Step(step, event::Step::Failed(_, _, _, error)) = event.event
        {
            self.add(&feature, &scenario, &step, &error);
        }
    }
}

#[cfg(test)]
mod tests {
    use cucumber::{StatsWriter as _, World as _, given, when};

    use super::Failed;

    #[derive(Debug, Default, cucumber::World)]
    struct Small;

    #[given("a start")]
    fn a_start(_: &mut Small) {}

    #[when(expr = "it says {string}")]
    fn it_says(_: &mut Small, said: String) {
        panic!("\n{said}\nand more");
    }

    const STEPS: &str = "\
Feature: Steps
  Background:
    Given a start

  Scenario: One that holds
    Given a start

  Scenario: One that fails
    When it says \"no\"
    Then nobody comes here

  Scenario Outline: Row <n>
    When it says \"row <n>\"

    Examples:
      # A comment above the table

      | n |
      | 1 |

      # and one in it
      | 2 |

  Rule: One
    Scenario: One with an unknown step
      Then nothing defines this
";
    const BACKGROUND: &str = "\
Feature: Background
  Background:
    When it says \"never began\"

  Scenario: One that never began
    Given a start
";

    #[test]
    fn each_scenario_that_failed_has_one_line_with_where_it_stands_and_why() {
        let root = std::env::temp_dir().join(format!("weft-features-failed-{}", std::process::id()));
        let folder = root.join("specs/features");
        std::fs::create_dir_all(&folder).unwrap();
        std::fs::write(folder.join("steps.feature"), STEPS).unwrap();
        std::fs::write(folder.join("background.feature"), BACKGROUND).unwrap();
        let failed = Failed::default();
        let runtime = tokio::runtime::Builder::new_current_thread().enable_all().build().unwrap();
        let summary = runtime.block_on(
            Small::cucumber()
                .with_writer(failed.beside_the_usual())
                .with_default_cli()
                .fail_on_skipped()
                .run(folder),
        );
        std::fs::remove_dir_all(root).unwrap();
        assert_eq!((summary.failed_steps(), summary.parsing_errors()), (5, 0));
        assert_eq!(
            failed.lines(),
            [
                "scenario-failed: specs/features/background.feature:5 One that never began | When it says \"never \
                 began\" | never began",
                "scenario-failed: specs/features/steps.feature:8 One that fails | When it says \"no\" | no",
                "scenario-failed: specs/features/steps.feature:19 Row 1 | When it says \"row 1\" | row 1",
                "scenario-failed: specs/features/steps.feature:22 Row 2 | When it says \"row 2\" | row 2",
                "scenario-failed: specs/features/steps.feature:25 One with an unknown step | Then nothing defines \
                 this | Step doesn't match any function",
            ]
        );
    }
}
