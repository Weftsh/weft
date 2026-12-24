use super::{shape, unscoped_in};

/// The lines that made the check necessary, as they stood: `install/self-host.sh`, line 420, and
/// `skills/weft/SKILL.md`, lines 9 and 10.
const INSTALLER: &str =
    "  Apps        http://<project>.$domain, previews at http://<branch>--<project>.$previews_domain";
const SKILL_PREVIEWS: &str =
    "`<branch>--<project>.<previews domain>`, behind GitHub sign-in; production is the `main` branch at";
const SKILL_PRODUCTION: &str =
    "`<project>.<platform domain>`. Everything here is the same operation whether it is run as a command or";

#[test]
fn refuses_the_lines_that_named_an_address_no_app_answers_at() {
    assert_eq!(unscoped_in(INSTALLER), ["<project>.$domain", "<branch>--<project>.$previews_domain"]);
    assert_eq!(unscoped_in(SKILL_PREVIEWS), ["<branch>--<project>.<previews domain>"]);
    assert_eq!(unscoped_in(SKILL_PRODUCTION), ["<project>.<platform domain>"]);
}

#[test]
fn refuses_every_way_a_domain_is_written_after_the_project() {
    assert_eq!(unscoped_in("at https://<project>.weft.sh."), ["<project>.weft.sh"]);
    assert_eq!(
        unscoped_in("at <branch>--<project>.preview.<domain>"),
        ["<branch>--<project>.preview.<domain>"]
    );
    assert_eq!(unscoped_in("\"http://<project>.${domain}/\""), ["<project>.${domain}"]);
    assert_eq!(unscoped_in("<project>.internal.example.com"), ["<project>.internal.example.com"]);
}

#[test]
fn passes_scoped_addresses_and_the_names_weft_gives_without_a_scope() {
    for line in [
        "http://<project>-<scope>.$domain and http://<branch>--<project>-<scope>.$previews_domain",
        "each reaches every other at `http://<project>.internal`.",
        "`weft dev` serves it at http://<branch>--<project>.localhost:3000",
        "weft projects get <project>. It prints the address",
        "`weft logs <project>`.",
        "the last word is <project>.",
    ] {
        assert_eq!(unscoped_in(line), Vec::<&str>::new(), "{line}");
    }
}

/// A repository with `SKILL_PRODUCTION` on the second line of each of `files`, and what the check says of it.
fn found_in(files: &[&str]) -> Vec<String> {
    let root = std::env::temp_dir().join(format!("weft-hosts-docs-{}", std::process::id()));
    for folder in ["install", "skills/weft", "docs/decisions", "crates/contracts/src", "crates/domain/src"] {
        std::fs::create_dir_all(root.join(folder)).unwrap();
    }
    for file in files {
        std::fs::write(root.join(file), format!("first\n{SKILL_PRODUCTION}\n")).unwrap();
    }
    let problems = shape(&root);
    std::fs::remove_dir_all(&root).unwrap();
    problems
}

#[test]
fn names_the_file_and_the_line_and_reads_nothing_that_records_the_past() {
    let read = [
        "README.md",
        "crates/contracts/src/projects.rs",
        "docs/guide.md",
        "install/self-host.sh",
        "skills/weft/SKILL.md",
    ];
    let past =
        ["CHANGELOG.md", "docs/e2e.md", "docs/decisions/0195-hosts.md", "crates/domain/src/hostname.rs"];
    let problems = found_in(&[&read[..], &past[..]].concat());
    let named: Vec<&str> =
        problems.iter().filter_map(|problem| problem.split_once(": ")).map(|p| p.0).collect();
    assert_eq!(named, read.map(|file| format!("{file}:2")), "{problems:?}");
}
