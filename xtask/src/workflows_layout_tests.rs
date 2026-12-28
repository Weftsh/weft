use super::{laid_out_otherwise, refused};
use crate::own_tree::whole;
use crate::scan::repo_files;
use crate::temp_folder::TempFolder;

/// Everything that is allowed, once.
const ALLOWED: &str = r##"# What it is for.
name: Every form there is

on:
  push:
    branches: [main, 'release/**', "v*"]
  workflow_dispatch:
permissions: {}
concurrency:
  group: >-
    a-${{ github.ref }}
    -b
env:
  LONG: >
    one line
    and another
  EMPTY: ""

jobs:
  build:
    # A comment has its line to itself,
  # at whatever column.
    name: >-
      Build
      it
    if: >
      github.ref == 'refs/heads/main' &&
      github.event_name == 'push'
    needs: [plan]
    runs-on: ubuntu-latest
    permissions:
      contents: read
    steps:
      - uses: actions/checkout@34e114876b0b11c390a56381ad16ebd13914f8d5 # v4.3.1
        with:
          sparse-checkout: |
            tools
          path: |-
            a
            b
      - name: 'A script, with a # that is no comment'
        env:
          TOKEN: ${{ secrets.TOKEN }}
        run: |
          # - { uses: a }
          echo "a: b" # and 'so' on

            echo 'it''s \ deeper'
      - run: "echo a: b"
    outputs:
      list: []
  other:
    needs:
      - build
      - "plan"
    runs-on: ubuntu-latest
"##;

/// `text` is refused in line `line`, with `how` in what is said.
#[track_caller]
fn refuses(text: &str, line: usize, how: &str) {
    let found = refused(".github/workflows/a.yml", text).unwrap_or_else(|| panic!("passed over:\n{text}"));
    assert!(found.starts_with(&format!(".github/workflows/a.yml:{line}: ")), "{found}\n{text}");
    assert!(found.contains(how), "{found}\n{text}");
}

/// The same, for lines in a job that is right but for them: `line` counts from the first of them.
#[track_caller]
fn refuses_in_a_job(lines: &str, line: usize, how: &str) {
    refuses(&format!("jobs:\n  a:\n{lines}\n"), line + 2, how);
}

#[test]
fn passes_everything_that_is_allowed() {
    assert_eq!(refused(".github/workflows/a.yml", ALLOWED), None);
}

#[test]
fn passes_the_repos_own_workflows_and_actions() {
    let files = repo_files(whole()).unwrap();
    assert!(files.iter().filter(|file| super::super::holds_steps(file)).count() >= 18);
    assert_eq!(laid_out_otherwise(whole(), &files), Vec::<String>::new());
}

/// Each of these passed `cargo xtask check` at fab38f90, though what it holds is refused in the one layout (#1802).
#[test]
fn refuses_what_the_checks_passed_over() {
    refuses_in_a_job("    steps:\n      - { uses: actions/checkout@v4 }", 2, "no braces");
    refuses_in_a_job("    steps:\n      - \"uses\": actions/checkout@v4", 2, "without quotes");
    refuses_in_a_job("    steps:\n      - run:\n          pnpm install", 2, "on the line of its key");
    refuses_in_a_job("    steps: # why\n      - run: pnpm install", 1, "a line to itself");
    refuses_in_a_job("    \"permissions\":\n      contents: write", 1, "without quotes");
    refuses("jobs:\n  a: # why\n    permissions:\n      contents: write\n", 2, "a line to itself");
    refuses("jobs: # why\n  a:\n    permissions:\n      contents: write\n", 1, "a line to itself");
    refuses_in_a_job("    env: { T: \"${{ secrets.T }}\" }", 1, "no braces");
    refuses_in_a_job("    env:\n      T: >-\n        ${{ secrets.T }}", 2, "reads `secrets`");
}

#[test]
fn refuses_what_is_not_one_plain_document() {
    for odd in
        ["name:\ta\n", "name: a\r\n", "\u{feff}name: a\n", "name: a\u{85}jobs: b\n", "name: a\u{2028}b\n"]
    {
        refuses(odd, 1, "no tab");
    }
    refuses_in_a_job("    steps:\n      - run: |\n          a\tb", 3, "no tab");
    refuses("name: a\n---\nname: b\n", 2, "one document");
    refuses("---\nname: a\n", 1, "one document");
    refuses("name: a\n...\n", 2, "one document");
    refuses("name: &a b\n", 1, "no anchor");
    refuses("name: &a b\nrun-name: *a\n", 1, "no anchor");
    refuses("name: !!str a\n", 1, "no anchor");
    refuses("name: ! a\n", 1, "no anchor");
    refuses("jobs: &a\n  b:\n", 1, "no anchor");
    refuses_in_a_job("    needs: &n [b]", 1, "no anchor");
    refuses("name: 'a\n", 1, "cannot be read as YAML");
    refuses("", 1, "keys at the start of their lines");
    refuses("# Nothing.\n", 2, "keys at the start of their lines");
    refuses("- a\n", 1, "keys at the start of their lines");
    refuses("{ name: a }\n", 1, "keys at the start of their lines");
}

#[test]
fn refuses_a_key_written_otherwise() {
    refuses("'name': a\n", 1, "without quotes");
    refuses("name : a\n", 1, "without quotes");
    refuses("name:  a\n", 1, "one space");
    refuses("jobs: \n  a:\n", 1, "one space");
    refuses("? name\n: a\n", 1, "without quotes");
    refuses("? [a]\n: b\n", 1, "without quotes");
    refuses("jobs:\n  a:\n    <<:\n      steps:\n", 3, "without quotes");
    refuses("jobs:\n  a:b: c\n", 2, "without quotes");
}

#[test]
fn refuses_a_level_that_is_not_two_columns_deeper() {
    refuses(" name: a\n", 1, "stands");
    refuses("jobs:\n    a:\n", 2, "stands");
    refuses("jobs:\n a:\n", 2, "stands");
    refuses_in_a_job("    steps:\n    - run: a", 2, "stands");
    refuses_in_a_job("    steps:\n        - run: a", 2, "stands");
    refuses_in_a_job("    steps:\n      -   run: a", 2, "stands");
    refuses_in_a_job("    steps:\n      - run: a\n        with:\n            a: b", 4, "stands");
    refuses_in_a_job("    needs:\n    - a", 2, "two columns deeper");
}

/// Both readers of steps begin one at `- ` alone, so what is under a lone `-` is in no step of its own.
#[test]
fn refuses_a_dash_alone_on_its_line() {
    refuses_in_a_job("    steps:\n      -\n        run: pnpm install", 3, "behind its `- `");
    refuses_in_a_job("    needs:\n      -\n        a", 3, "behind its `- `");
    refuses_in_a_job("    needs:\n      -", 2, "behind its `- `");
}

#[test]
fn refuses_braces_and_lists_written_otherwise() {
    refuses_in_a_job("    permissions: { contents: write }", 1, "no braces");
    refuses_in_a_job("    permissions: { }", 1, "no braces");
    refuses_in_a_job("    needs: [a,\n      b]", 1, "one line");
    refuses_in_a_job("    needs: [[a], b]", 1, "only texts");
    refuses_in_a_job("    needs: [a: b]", 1, "only texts");
    refuses_in_a_job("    needs:\n      - [a]", 2, "no list in a list");
    refuses_in_a_job("    needs:\n      - - a", 2, "no list in a list");
    refuses_in_a_job("    needs:\n      - {}", 2, "no braces");
}

/// `parse_needs` reads a list on the line below its key as no needs at all.
#[test]
fn refuses_what_stands_on_the_line_below_its_key() {
    refuses_in_a_job("    needs:\n      [a]", 1, "on the line of its key");
    refuses_in_a_job("    permissions:\n      {}", 1, "on the line of its key");
    refuses_in_a_job("    steps:\n      - run:\n          |\n          a", 2, "on the line of its key");
    refuses_in_a_job("    name:\n      a", 1, "on the line of its key");
}

#[test]
fn refuses_a_text_that_goes_on_or_holds_an_escape() {
    refuses_in_a_job("    name: a\n      b", 1, "ends on that line");
    refuses_in_a_job("    name: \"a\n      b\"", 1, "ends on that line");
    refuses_in_a_job("    needs:\n      - a\n        b", 2, "ends on that line");
    refuses_in_a_job(r#"    name: "\x61""#, 1, "no escape");
    refuses_in_a_job("    name: 'it''s'", 1, "no escape");
    refuses_in_a_job(r#"    needs: ["\x61"]"#, 1, "no escape");
}

#[test]
fn refuses_a_text_over_lines_where_no_reader_expects_one() {
    refuses_in_a_job("    steps:\n      - run: >\n          pnpm install", 2, "`|` under");
    refuses_in_a_job("    if: |\n      a", 1, "`|` under");
    refuses_in_a_job("    needs: >-\n      a", 1, "`|` under");
    refuses_in_a_job("    env:\n      path: |\n        ${{ Secrets.T }}", 2, "`|` under");
    refuses_in_a_job("    env:\n      name: >\n        ${{ Secrets['T'] }}", 2, "reads `secrets`");
    refuses_in_a_job("    needs:\n      - |\n        a", 2, "behind its `- `");
    for sign in ["|+", "|2", "|2-"] {
        refuses_in_a_job(&format!("    steps:\n      - run: {sign}\n          a"), 2, "`|` under");
    }
}

/// The readers know the lines of a `run` for a script, and take those of any other text for keys and comments. Each of
/// these switched off a refusal: of a checkout that keeps the job's token, of pnpm outside `web/`, of a run that is ended.
#[test]
fn refuses_a_text_whose_lines_the_readers_take_for_keys() {
    let checkout = "    steps:\n      - uses: actions/checkout@34e114876b0b11c390a56381ad16ebd13914f8d5 # v4.3.1\n        \
                    with:\n          sparse-checkout: |\n            ";
    for line in ["persist-credentials: false", "persist-credentials : false", "- persist-credentials: false"]
    {
        refuses_in_a_job(&format!("{checkout}{line}\n            tools"), 4, "no `:`");
        refuses_in_a_job(&format!("{checkout}tools\n            {line}"), 4, "no `:`");
    }
    for line in ["working-directory: web", "run: echo", "uses:a"] {
        let step = format!("    steps:\n      - run: pnpm install\n        name: >-\n          {line}");
        refuses_in_a_job(&step, 3, "no `:`");
    }
    refuses("concurrency:\n  group: >-\n    a cancel-in-progress: false\n", 2, "no `:`");
    refuses("concurrency:\n  group: >-\n    a\n    # b\n", 2, "no `#`");
    refuses("env:\n  A: >\n    a # b\n", 2, "no `#`");
    refuses_in_a_job("    if: >\n      a ||\n      b: c", 1, "no `:`");
}

/// The readers of steps know a step's own keys by their names, however deep they stand: the script here was `echo`.
#[test]
fn refuses_a_name_of_a_steps_own_key_under_env_or_with() {
    let hidden = "jobs:\n  a:\n    steps:\n      - run: pnpm install\n        env:\n          run: echo\n";
    assert_eq!(super::super::problems(hidden), Vec::new());
    refuses(hidden, 6, "another name");
    refuses(&hidden.replace("run: echo", "run: >\n            echo"), 6, "another name");
    refuses(&hidden.replace("run: echo", "working-directory: web"), 6, "another name");
    for key in ["continue-on-error", "env", "uses", "with"] {
        refuses_in_a_job(
            &format!("    steps:\n      - uses: a@b\n        with:\n          {key}: a"),
            4,
            "another name",
        );
    }
}

#[test]
fn refuses_a_comment_beside_anything_but_a_version() {
    refuses("name: a # why\n", 1, "a line to itself");
    refuses_in_a_job("    steps:\n      - uses: # v4\n          a@b", 2, "a line to itself");
    refuses_in_a_job("    steps:\n      - run: | # why\n          a", 2, "a line to itself");
    refuses_in_a_job("    steps:\n      - # why\n        run: a", 2, "a line to itself");
    refuses_in_a_job("    needs: [a, # why\n      b]", 1, "a line to itself");
}

#[test]
fn refuses_a_file_that_is_no_text() {
    let root = TempFolder::new("workflows-layout");
    let file = ".github/workflows/a.yml".to_owned();
    std::fs::create_dir_all(root.join(".github/workflows")).unwrap();
    std::fs::write(root.join(&file), [b'a', 0xff]).unwrap();
    let found = laid_out_otherwise(&root, &[file, "a.yml".to_owned()]);
    assert_eq!(found.len(), 1, "{found:?}");
    assert!(found[0].contains(".github/workflows/a.yml cannot be read"), "{found:?}");
}
