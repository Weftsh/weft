use super::*;
use crate::temp_folder::TempFolder;

fn root_with(file: &str, text: &str) -> TempFolder {
    let root = TempFolder::new("reading");
    let path = root.join(file);
    std::fs::create_dir_all(path.parent().unwrap()).unwrap();
    std::fs::write(path, text).unwrap();
    root
}

fn found(file: &str, text: &str) -> Vec<String> {
    shape(&root_with(file, text), &[file.to_owned()])
}

#[test]
fn refuses_the_guide_as_large_as_it_had_grown() {
    let grown = found("CLAUDE.md", &"- A fix nobody needs today.\n".repeat(5_000));
    assert!(matches!(grown.as_slice(), [one] if one.starts_with("CLAUDE.md: 140000 bytes")), "{grown:?}");
    assert!(found("CLAUDE.md", "# Weft Deploy\n").is_empty());
}

#[test]
fn refuses_a_guide_that_sends_its_reader_to_nothing() {
    let guide = "When it fails: `tools/known.sh <word>...`, then `docs/solutions/`, `docs/decisions/*` and docs/gone.md.";
    let missing = leads_nowhere(guide, |path| path != "docs/gone.md");
    assert_eq!(missing, ["CLAUDE.md sends its reader to docs/gone.md, which is not there"]);
    for path in ["REVIEWS.md", "web/gone", "xtask/src/gone.rs"] {
        assert_eq!(leads_nowhere(&format!("Read '{path}'."), |_| false).len(), 1, "{path}");
    }
}

#[test]
fn refuses_a_file_read_whole_beside_the_guide() {
    let whole = leads_nowhere("The rest: @docs/working/known-fixes.md", |_| true);
    assert!(matches!(whole.as_slice(), [one] if one.contains("read whole beside it")), "{whole:?}");
    assert!(leads_nowhere("`@weft/ui`, someone@weft.sh", |_| false).is_empty());
}

#[test]
fn refuses_an_agent_with_every_tool_or_a_long_brief() {
    let every = "---\nname: fix\ndescription: Fixes.\n---\n\nFix it.\n";
    assert_eq!(found(".claude/agents/fix.md", every).len(), 1);
    assert_eq!(
        found(".claude/agents/fix.md", &format!("{every}tools: Bash\n")).len(),
        1,
        "said in the brief alone"
    );
    let few = "---\nname: fix\ntools: Bash, Read\n---\n\nFix it.\n";
    assert!(found(".claude/agents/fix.md", few).is_empty());
    assert_eq!(found(".claude/agents/fix.md", &format!("{few}{}", "Read on. ".repeat(300))).len(), 1);
}

#[test]
fn refuses_a_skill_of_sixty_lines() {
    let skill = |lines: usize| "Look at the change.\n".repeat(lines);
    assert!(found(".claude/skills/try-a-change/SKILL.md", &skill(59)).is_empty());
    let long = found(".claude/skills/try-a-change/SKILL.md", &skill(60));
    assert!(
        matches!(long.as_slice(), [one] if one.starts_with(".claude/skills/try-a-change/SKILL.md: 60 lines")),
        "{long:?}"
    );
    assert_eq!(found(".claude/skills/try-a-change/more.md", &skill(60)).len(), 1, "a file beside it");
    assert!(found("skills/weft/SKILL.md", &skill(60)).is_empty(), "the one Weft's users install");
}

#[test]
fn refuses_a_skill_that_names_a_script_that_is_not_there() {
    let file = ".claude/skills/screen-pictures/SKILL.md";
    let named = "Start it: `bash tools/factory/stack.sh up`; then [the page](tools/factory/pictures.py).\n";
    let root = root_with(file, named);
    std::fs::create_dir_all(root.join("tools/factory")).unwrap();
    std::fs::write(root.join("tools/factory/stack.sh"), "").unwrap();
    let missing = shape(&root, &[file.to_owned()]);
    assert_eq!(missing, [format!("{file} names tools/factory/pictures.py, which is not there")]);
    for named in
        ["Run ./tools/gone.sh.", "git show origin/main:tools/gone.sh", "tools/gone.sh; tools/gone.sh"]
    {
        assert_eq!(
            found(file, named),
            [format!("{file} names tools/gone.sh, which is not there")],
            "{named}"
        );
    }
    assert!(found(file, "web/tools/gone.sh is no path from the top, and `tools:` is no path.").is_empty());
}

#[test]
fn holds_the_decisions_made_from_here_on_and_none_before() {
    let long = "Why. ".repeat(1_000);
    assert!(found("docs/decisions/0221-folders-someone-else-wrote.md", &long).is_empty());
    assert_eq!(found("docs/decisions/0241-x.md", &long).len(), 1);
}

#[test]
fn refuses_two_decisions_with_one_number() {
    let files = [
        "docs/decisions/0253-main-keeps-its-compiled-dependencies.md",
        "docs/decisions/0254-a-lost-start-is-made-up-for.md",
        "docs/decisions/0254-why-apps-stay-at-the-limit.md",
        "docs/decisions/README.md",
    ]
    .map(str::to_owned);
    let shared = share_a_number(&files);
    assert!(
        matches!(shared.as_slice(), [one] if one.contains("0254-why-apps") && one.contains("0254-a-lost")),
        "{shared:?}"
    );
    assert!(share_a_number(&files[..2]).is_empty());
}

#[test]
fn refuses_two_flows_with_one_number() {
    let flows = |names: &[&str]| -> Vec<String> {
        share_a_number(&names.iter().map(|name| format!("docs/e2e/{name}.md")).collect::<Vec<_>>())
    };
    let shared = flows(&["208-c", "209-a", "209-b"]);
    assert!(
        matches!(shared.as_slice(), [one] if one.starts_with("docs/e2e/209-b.md: docs/e2e/209-a.md has")),
        "{shared:?}"
    );
    for inside in ["4-a", "5-a", "6-a", "3-4-a", "6-7-a"] {
        assert_eq!(flows(&["4-6-rollback", inside]).len(), 1, "4-6 and {inside}");
    }
    let apart = [
        "3-a",
        "4-6-rollback",
        "7-8-the-control-plane-down",
        "9-a",
        "215-404-pages",
        "216-a",
        "stack",
        "walk",
    ];
    assert_eq!(flows(&apart), [""; 0]);
    let decision = "docs/decisions/0209-a.md".to_owned();
    assert!(share_a_number(&[decision, "docs/e2e/209-a.md".to_owned()]).is_empty(), "a flow is no decision");
}

/// What `shape` says of a repository with these files, by their names and what they hold.
fn found_in(files: &[(&str, &str)]) -> Vec<String> {
    let root = TempFolder::new("flows");
    for (file, text) in files {
        let path = root.join(file);
        std::fs::create_dir_all(path.parent().unwrap()).unwrap();
        std::fs::write(path, text).unwrap();
    }
    shape(&root, &files.iter().map(|(file, _)| (*file).to_owned()).collect::<Vec<_>>())
}

const FLOW_47: &str = "docs/e2e/47-a-custom-domains-dns-record.md";
const INDEX: &str =
    "# End-to-end runs by hand\n\n- [47. A custom domain's `CNAME`](e2e/47-a-custom-domains-dns-record.md)\n";

#[test]
fn refuses_a_flow_or_their_index_as_large_as_it_had_grown() {
    let flow = "# 47. A custom domain's DNS record\n\nSee [the stack](stack.md#ports), [ours](https://weft.sh/docs).\n";
    let stack = ("docs/e2e/stack.md", "# The stack\n");
    let index = format!("{INDEX}- [The stack](./e2e/stack.md)\n");
    assert_eq!(found_in(&[("docs/e2e.md", &index), (FLOW_47, flow), stack]), [""; 0]);
    let grown = "What a run showed.\n".repeat(1_600);
    let many = format!("{index}{grown}");
    assert_eq!(found_in(&[("docs/e2e.md", &many), (FLOW_47, flow), stack]), [""; 0], "room for more flows");
    for (index, flow, large) in [
        (format!("{many}{grown}"), flow.to_owned(), "docs/e2e.md: 60"),
        (index, format!("{flow}{grown}"), "docs/e2e/47-a-custom-domains-dns-record.md: 30"),
    ] {
        let found = found_in(&[("docs/e2e.md", &index), (FLOW_47, &flow), stack]);
        assert!(matches!(found.as_slice(), [one] if one.starts_with(large)), "{large}: {found:?}");
    }
}

#[test]
fn refuses_a_link_to_a_flow_that_is_not_there() {
    let index = format!("{INDEX}- [48. A project's production branch](e2e/48-gone.md)\n");
    let flow = "As [flow 48](48-gone.md) does.\n\n```sh\ngrep '[a](b.md)' x\n```\n\n`[a](b.md)`\n";
    assert_eq!(
        found_in(&[("docs/e2e.md", &index), (FLOW_47, flow)]),
        [
            "docs/e2e.md links to e2e/48-gone.md, which is not there",
            "docs/e2e/47-a-custom-domains-dns-record.md links to 48-gone.md, which is not there"
        ]
    );
}

/// The first two passed until #2100: no fence is open where GitHub shows the link.
#[test]
fn reads_a_flows_links_where_github_shows_them() {
    for (flow, refused) in [
        ("    ```\n\n[flow 48](48-gone.md)\n", 1),
        ("> ```\n> code\n\n[flow 48](48-gone.md)\n", 1),
        ("> ```\n> [a](b.md)\n> ```\n\n    [a](b.md)\n", 0),
        ("~~~\n[a](b.md)\n~~~\n", 0),
    ] {
        let found = found_in(&[("docs/e2e.md", INDEX), (FLOW_47, flow)]);
        assert_eq!(found.len(), refused, "{flow}: {found:?}");
        assert!(found.iter().all(|one| one.contains("links to 48-gone.md")), "{found:?}");
    }
}

#[test]
fn refuses_a_flow_that_the_index_does_not_link_to() {
    let from_a_flow = "See [flow 48](48-a-projects-production-branch.md).\n";
    let found = found_in(&[
        ("docs/e2e.md", INDEX),
        (FLOW_47, from_a_flow),
        ("docs/e2e/48-a-projects-production-branch.md", "# 48. A project's production branch\n"),
    ]);
    assert!(
        matches!(found.as_slice(), [one] if one.starts_with("docs/e2e/48-a-projects-production-branch.md: docs/e2e.md has no link")),
        "{found:?}"
    );
}

/// Headings and rows of `docs/e2e.md` at baf38192, the last commit with every flow in it.
#[test]
fn refuses_a_flow_written_into_the_index_as_before() {
    for old in [
        "### 47. A custom domain's DNS record",
        "### 4–6. Rollback, a custom domain, a signed push",
        "| 5 | A custom domain serves production | 2026-12-02 | Pass |",
    ] {
        let found = found_in(&[("docs/e2e.md", &format!("{INDEX}\n{old}\n")), (FLOW_47, "# 47.\n")]);
        assert!(
            matches!(found.as_slice(), [one] if one.starts_with("docs/e2e.md:5: a flow is written here")),
            "{found:?}"
        );
    }
    for fine in ["### What a run says", "| Area | Flows |", "| `site` | 1, 27, 43 |", "## 2 kinds of run"] {
        assert!(!holds_a_flow(fine), "{fine}");
    }
}

/// The files of `specs/` a change left, each empty but the README.
fn found_in_specs(readme: &str, models: &[&str]) -> Vec<String> {
    let root = root_with(SPECS, readme);
    let models = models.iter().map(|file| format!("specs/tla/{file}"));
    shape(&root, &models.chain([SPECS.to_owned()]).collect::<Vec<_>>())
}

#[test]
fn refuses_a_model_with_no_file_that_says_what_it_claims() {
    let model = ["Names.tla", "NamesMC.tla", "NamesMC.cfg"];
    assert_eq!(
        found_in_specs("# Specs\n", &model),
        [
            "specs/tla/Names.tla: no specs/tla/Names.md beside it: write there what it models, what was checked and what \
          it claims (specs/README.md says how)"
        ]
    );
    let said = [&model[..], &["Names.md"]].concat();
    assert_eq!(found_in_specs("# Specs\n", &said), Vec::<String>::new());
    // A part of a model, and one model's second run: neither is a model of its own.
    let parts = [&said[..], &["NamesClaims.tla", "NamesTwoMC.tla", "NamesTwoMC.cfg"]].concat();
    assert_eq!(found_in_specs("# Specs\n", &parts), Vec::<String>::new());
}

/// The first lines of a row and of a section as `main` had them until #791.
#[test]
fn refuses_a_model_written_into_the_readme_of_all() {
    let readme = "# Specs\n\n| Spec | What it models | Checked |\n| --- | --- | --- |\n\
                  | `Uptime.tla` | Uptime checks of one project's production | **Yes** |\n\
                  | `RunOnceMC` (of `JobLease.tla`) | A one-off command's job | **Yes** |\n\n\
                  ## What `Uptime` claims\n\n## What `<Name>` claims\n\n| `features/` | promises |\n";
    let said = |line: u32, name: &str| {
        format!(
            "specs/README.md:{line}: `{name}` is written here: it goes in its own file, specs/tla/{name}.md"
        )
    };
    assert_eq!(found_in_specs(readme, &[]), [said(5, "Uptime"), said(6, "RunOnceMC"), said(8, "Uptime")]);
}
