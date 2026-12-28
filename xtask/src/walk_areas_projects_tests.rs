use super::*;
use crate::scan::{in_every_layout, strip_all_ts_comments};

fn made(text: &str) -> Vec<String> {
    projects(&strip_all_ts_comments(text)).into_iter().collect()
}

/// The lines of #1914, as they stood in the two files.
pub(in crate::walk_areas) const FREEZE: &str = r#"  // One that sleeps until a deploy goes on beside it, and one whose deploy waits 20 seconds for it to listen.
  for (const [name, after] of [["drowsy", 0], ["tardy", 20_000]]) {
    await repo(name, { "server.js": app.replace("2000", after), "package.json": { name, scripts: { start: "node server.js" } } });
    await weft(`projects create ${name} --repo acme/${name}`, { code: 0 });
  }"#;
pub(in crate::walk_areas) const NETWORKS: &str = r#"  await repo("tardy", {
    "package.json": { name: "tardy", private: true, scripts: { start: "node server.js" } },
  });
  await weft("projects create tardy --repo acme/tardy", { code: 0 });"#;

#[test]
fn reads_the_projects_an_area_makes() {
    assert_eq!(made(FREEZE), ["drowsy", "tardy"]);
    assert_eq!(made(NETWORKS), ["tardy"]);
    // As `once-cli`, `vars`, `hq` and `once` are made: after a flag, as a list, by someone, and over the API.
    for (text, name) in [
        (r#"weft("--idempotency-key k projects create once-cli --repo acme/once")"#, "once-cli"),
        (r#"weft(["projects", "create", "vars", "--repo", "acme/vars"], { code: 6 })"#, "vars"),
        (r#"weft(["--json", 'projects', 'create', 'vars', "--repo", "acme/vars"])"#, "vars"),
        (r#"ada.weft("projects create hq --repo acme/site", { code: 0 })"#, "hq"),
        (r#"send("walk-create", { name: "once", repo: "acme/once" })"#, "once"),
    ] {
        assert_eq!(made(text), [name], "{text}");
    }
}

#[test]
fn reads_a_name_given_before() {
    let create = "await weft(`projects create ${name} --repo acme/${name}`)";
    let list = r#"await op(["projects", "create", name, "--repo", "acme/one"])"#;
    for (given, names) in [
        ("const name = \"one\";", &["one"][..]),
        ("const [other, name] = [\"one\", \"two\"];", &["two"]),
        ("for (const name of [\"one\", \"two\"])", &["one", "two"]),
        ("for (const name of [\n  \"a, ]b\",\n  \"two\",\n])", &["a, ]b", "two"]),
        ("const ALL = [\"one\", \"two\"];\nfor (const name of ALL)", &["one", "two"]),
        ("const [ONE, TWO] = [\"one\", \"two\"];\nfor (const name of [ONE, TWO])", &["one", "two"]),
        // The nearest is the one that is meant.
        ("const name = \"far\";\nfor (const name of [\"near\"])", &["near"]),
    ] {
        assert_eq!(made(&format!("{given} {create};")), names, "{given}");
        assert_eq!(made(&format!("{given} {list};")), names, "{given}");
    }
}

#[test]
fn leaves_what_is_known_only_as_it_runs_to_the_walk() {
    for none in [
        "const project = async (name) => weft(`projects create ${name} --repo acme/${name}`);",
        "for (const name of names()) weft(`projects create ${name} --repo acme/one`);",
        "for (const n of [1, 2]) weft(`projects create p${n} --repo acme/one`);",
        "for (const { name } of [{ name: \"one\" }]) weft(`projects create ${name} --repo acme/one`);",
        "const names = \"one\"; weft(`projects create ${name} --repo acme/one`);",
        "const name = \"on\" + \"e\"; weft(`projects create ${name} --repo acme/one`);",
        "const name = name; weft(`projects create ${name} --repo acme/one`);",
        r#"weft("projects create", { code: 2 })"#,
        r#"weft("projects list")"#,
        r#"{ name: "gate", scripts: { start: "node server.js" } }"#,
        r#"// weft("projects create gone --repo acme/gone")"#,
        r#"weft(["projects", "create""#,
        r#"weft(["projects", "create", "one""#,
    ] {
        assert_eq!(made(none), [""; 0], "{none}");
    }
}

#[test]
fn sees_a_project_in_every_layout() {
    let as_it_runs = "a name made as the walk runs is held by `makes` in tools/walk/send.mjs";
    let passed_over = [("put together", as_it_runs), ("by a name", as_it_runs)];
    for piece in [
        r#"weft(["projects", "create", "gate", "--repo", "acme/one"])"#,
        r#"send("walk-create", { name: "gate", repo: "acme/one" })"#,
        r#"for (const name of ["one", "gate"]) weft(`projects create ${name} --repo acme/one`)"#,
    ] {
        in_every_layout(piece, "\"gate\"", &passed_over, |text| made(text).iter().any(|name| name == "gate"));
    }
}
