use std::path::Path;

use super::*;
use crate::scan::{Strings, at_the_edges};

/// Held to the scenarios there are, which their runners find a definition for each step of. A change to a file of steps
/// runs this test (`READ_BY_TESTS`); one to a feature file does not, for its own runner refuses a step nobody defined.
#[test]
fn finds_a_definition_for_every_step_the_runners_run() {
    let root = Path::new(env!("CARGO_MANIFEST_DIR")).join("..");
    let files = crate::scan::repo_files(&root).unwrap();
    let all = all_run(&root).unwrap();
    for runner in &RUNNERS {
        let of_steps = files.iter().filter(|file| file.starts_with(runner.steps) && runner.has(file));
        let steps: Vec<Definition> = of_steps
            .flat_map(|file| read(file, &std::fs::read_to_string(root.join(file)).unwrap()).unwrap().steps)
            .collect();
        let used: Vec<&(String, Scenario)> = all.iter().filter(|(file, _)| runner.runs(file)).collect();
        assert!(!used.is_empty(), "{}", runner.name);
        let mut known = BTreeSet::new();
        for (file, scenario) in used {
            let named = scenario.named(file);
            for step in &scenario.steps {
                let is_known =
                    known.contains(&(step.kind, &step.text)) || steps.iter().any(|s| s.is_of(step));
                assert!(
                    is_known,
                    "{named}: no definition in {} was read for its step `{}`, a `{}`. If {} do run it, its definition \
                     is written in a way `read` in xtask/src/scenario_steps.rs does not know: write it as those beside \
                     it are, at the start of a line and with its words in place, or teach `read` that way",
                    runner.steps, step.text, step.kind, runner.name,
                );
                known.insert((step.kind, &step.text));
            }
        }
    }
}

const RUST_STEPS: &str = r##"use crate::world::World;

/// What two steps use.
fn helper() {}

// Why it waits.
#[given("a shop (small/large)")]
#[when(expr = "the shop {string} opens {int} day(s) a week")]
async fn opens(w: &mut World) {
    w.say(r#"
}
#[given("in a text")]
"#);
}

#[then(
    regex = r#"^it says "([^"]+)"$"#
)]
fn says(_: &mut World) {}
#[then("a text of \
        two lines")]
fn two() {
    helper();
    match told() {
        Some(it) => it.runs(),
        None => {}
    }
    last();
}
"##;

const TYPESCRIPT_STEPS: &str = r#"const AND_WAIT = "and wait {int} second(s)";

Given("the {word} is/are slow", async ({ page }) => {
  await page.goto("/");
});
// Why.
When(
  /^I (?:open|close) "([^"\/]+)" \/ go$/i,
  async () => {},
);

const twice = () => 2;
Then(`I look ${AND_WAIT}`, () => expect(twice()).toBe(2));
"#;

/// Whether the step at `line` of `text` is what a scenario says as `kind` and `said`.
fn is_of(file: &str, text: &str, line: usize, kind: &'static str, said: &str) -> bool {
    let steps = read(file, text).unwrap().steps;
    let step = steps.iter().find(|step| step.line == line).unwrap();
    step.is_of(&Step { kind, text: said.to_owned() })
}

#[test]
fn reads_each_way_a_step_is_written_in() {
    let lines = |file, text| read(file, text).unwrap().steps.iter().map(|s| s.line).collect::<Vec<_>>();
    assert_eq!(lines("a.rs", RUST_STEPS), [7, 8, 16, 20]);
    assert_eq!(lines("a.ts", TYPESCRIPT_STEPS), [3, 7, 13]);

    let rust = |line, kind, said| is_of("a.rs", RUST_STEPS, line, kind, said);
    // Plain words are those words alone, and cucumber keeps the kinds apart.
    assert!(rust(7, "given", "a shop (small/large)"));
    assert!(!rust(7, "given", "a shop small") && !rust(7, "when", "a shop (small/large)"));
    assert!(rust(8, "when", r#"the shop "A \"B\"" opens 1 day a week"#));
    assert!(rust(8, "when", "the shop 'A' opens -2 days a week"));
    assert!(!rust(8, "when", r#"the shop "A" opens two days a week"#));
    assert!(rust(16, "then", r#"it says "yes""#) && !rust(16, "then", r#"it says """#));
    assert!(rust(20, "then", "a text of two lines"));

    let typescript = |line, said| is_of("a.ts", TYPESCRIPT_STEPS, line, "then", said);
    assert!(typescript(3, "the page is slow") && typescript(3, "the pages are slow"));
    assert!(!typescript(3, "the page was slow"));
    assert!(typescript(7, r#"i close "a" / go"#) && !typescript(7, r#"I shut "a" / go"#));
    assert!(typescript(13, "I look and wait 3 seconds"));
}

#[test]
fn refuses_a_step_whose_words_or_end_it_cannot_read() {
    for (file, text) in [
        ("a.rs", "#[given(regex = OPENS)]\nfn a() {}\n"),
        ("a.rs", "#[given(expr = \"the {colour} shop\")]\nfn a() {}\n"),
        ("a.rs", "#[given(\"a shop\")]\nfn a() {\n"),
        ("a.rs", "#[given(\"a shop\")]\nfn a() {\n}\n\n    late();\n}\n"),
        ("a.ts", "Given(\"a shop\", () => {\nopen();\n  late();\n});\n"),
        ("a.ts", "\nGiven(`I open ${where()}`, () => {});\n"),
        ("a.ts", "Given(\"a \" + shop, () => {});\n"),
    ] {
        let refused = read(file, text).unwrap_err().to_string();
        assert!(refused.contains("a.") && refused.contains("teach"), "{text}: {refused}");
    }
}

#[test]
fn reads_a_step_wherever_it_is_code_and_nowhere_else() {
    at_the_edges("#[given(\"a shop\")]\nfn a() {\n    open();\n}", Strings::Skipped, |text| {
        !read("a.rs", text).unwrap().steps.is_empty()
    });
}

/// The lines of the steps that `old` replaced by `new` changes: themselves, and for something else in their file.
fn after(file: &str, text: &str, old: &str, new: &str) -> [Vec<usize>; 2] {
    assert_eq!(text.matches(old).count(), 1, "{old:?} stands in it once");
    let read = |text: &str| read(file, text).unwrap();
    let steps = differing(&read(text), read(&text.replace(old, new)));
    let of = |itself| steps.iter().filter(|(_, own)| *own == itself).map(|(step, _)| step.line).collect();
    [of(true), of(false)]
}

#[test]
fn a_step_is_changed_from_the_comment_above_it_to_its_end_and_by_anything_beside_the_steps() {
    let rust = |old, new| after("a.rs", RUST_STEPS, old, new);
    for (old, new) in [
        ("Why it waits", "Why it does"),
        ("(small/large)", "(small)"),
        ("day(s)", "days"),
        ("in a text", "in it"),
        ("w.say(", "w.ask("),
    ] {
        assert_eq!(rust(old, new), [vec![7, 8], vec![]], "{old:?} to {new:?}");
    }
    assert_eq!(rust("    helper();\n", ""), [vec![20], vec![]]);
    // Its end is that of its function, not of an arm that does nothing.
    assert_eq!(rust("last()", "the_last()"), [vec![20], vec![]]);
    // One that is gone, or only moved, changes none.
    let none = [Vec::<usize>::new(), Vec::new()];
    let (_, two) = RUST_STEPS.split_once("fn says(_: &mut World) {}\n").unwrap();
    assert_eq!(rust(two, ""), none);
    assert_eq!(rust("// Why it waits.", "\n\n// Why it waits."), none);
    assert_eq!(rust("fn helper() {}", "fn helper() { wait(); }"), [vec![], vec![7, 8, 16, 20]]);
    assert_eq!(rust("// Why it waits.\n", "// Why it waits.\n\n"), [vec![8, 9], vec![17, 21]]);

    let typescript = |old, new| after("a.ts", TYPESCRIPT_STEPS, old, new);
    assert_eq!(typescript("// Why.", "// Why not."), [vec![7], vec![]]);
    assert_eq!(typescript("goto(\"/\")", "goto(\"/a\")"), [vec![3], vec![]]);
    assert_eq!(typescript("() => 2;", "() => 1 + 1;"), [vec![], vec![3, 7, 13]]);
}

#[test]
fn each_step_has_a_scenario_before_any_has_a_second_and_those_changed_themselves_come_first() {
    let steps = |uses: &[&[usize]]| -> Vec<Changed> {
        uses.iter().map(|uses| Changed { said: String::new(), uses: uses.to_vec() }).collect()
    };
    let chosen = |own: &[&[usize]], others: &[&[usize]], most, taken: &[usize]| {
        choose(&[steps(own), steps(others)], most, &mut taken.iter().copied().collect())
    };
    assert_eq!(chosen(&[&[1, 2, 3], &[4, 5], &[]], &[], 9, &[]), [1, 4, 2, 5, 3]);
    assert_eq!(chosen(&[&[1, 2, 3], &[4, 5]], &[], 3, &[]), [1, 4, 2]);
    // One scenario may be the first of two steps, and one the change names anyway is the first of its steps.
    assert_eq!(chosen(&[&[1, 2], &[1, 3], &[4]], &[], 2, &[]), [1, 4]);
    assert_eq!(chosen(&[&[1, 2], &[3]], &[], 1, &[1]), [3]);
    // The others wait for all of those that changed themselves, however few places are left.
    assert_eq!(chosen(&[&[7, 8]], &[&[1], &[2]], 3, &[]), [7, 8, 1]);
}
