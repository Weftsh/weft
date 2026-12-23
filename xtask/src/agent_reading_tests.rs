use super::*;

fn root_with(file: &str, text: &str) -> std::path::PathBuf {
    let root =
        std::env::temp_dir().join(format!("weft-reading-{}-{}", std::process::id(), file.replace('/', "-")));
    let path = root.join(file);
    std::fs::create_dir_all(path.parent().unwrap()).unwrap();
    std::fs::write(path, text).unwrap();
    root
}

fn found(file: &str, text: &str) -> Vec<String> {
    let root = root_with(file, text);
    let found = shape(&root, &[file.to_owned()]);
    std::fs::remove_dir_all(root).unwrap();
    found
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
