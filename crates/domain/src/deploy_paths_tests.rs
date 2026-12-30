use proptest::prelude::*;

use super::*;

fn paths(text: &str) -> DeployPaths {
    DeployPaths::parse(text).unwrap()
}

#[test]
fn reads_one_text_and_writes_the_same_paths_back() {
    for (text, kept) in [
        ("", vec![]),
        (" , ,", vec![]),
        ("package.json", vec!["package.json"]),
        (" services/webhooks/ ,,packages/shared/**, ", vec!["services/webhooks", "packages/shared/**"]),
        ("b, a, b/, a", vec!["b", "a"]),
        ("! docs/ , docs", vec!["!docs", "docs"]),
        ("app/[slug]/page.tsx", vec!["app/[slug]/page.tsx"]),
        ("my site /, .github, a..b", vec!["my site", ".github", "a..b"]),
    ] {
        let read = paths(text);
        assert_eq!(read.paths(), kept, "{text:?}");
        assert_eq!(read.is_empty(), kept.is_empty());
        assert_eq!(paths(&read.to_string()), read, "{text:?} written back");
        assert_eq!(DeployPaths::from_kept(read.paths()), read, "{text:?} kept");
    }
}

#[test]
fn refuses_what_names_nothing_in_a_repository_and_says_which_path() {
    use DeployPathsError as E;
    type Why = fn(String) -> E;
    let cases: [(&str, Why); 20] = [
        ("/etc", E::Absolute),
        ("/", E::Absolute),
        ("!/docs", E::Absolute),
        (".", E::Folder),
        ("./web", E::Folder),
        ("web/../api", E::Folder),
        ("!..", E::Folder),
        (".git/hooks", E::Folder),
        ("a//b", E::Folder),
        ("a//", E::Folder),
        ("a/ /", E::Folder),
        ("a\\b", E::Character),
        ("a\u{7f}b", |_| E::Character("a\u{fffd}b".to_owned())),
        ("a\nb", |_| E::Character("a\u{fffd}b".to_owned())),
        ("!", E::Nothing),
        ("a?.ts", E::Pattern),
        ("src/{a", E::Pattern),
        ("b}/src", E::Pattern),
        ("!docs/?", E::Pattern),
        ("**/.git", E::Folder),
    ];
    for (path, why) in cases {
        let refused = DeployPaths::parse(&format!("web, {path}, api")).unwrap_err();
        assert_eq!(refused, why(path.to_owned()), "{path:?}");
        assert!(refused.to_string().contains(&format!("`{}`", named(path))), "{refused}");
    }
    let pattern = DeployPaths::parse("src/*.{ts,tsx}").unwrap_err().to_string();
    assert_eq!(
        pattern,
        "the deploy path `src/*.{ts` has `?`, `{` or `}`: only `*` and `**` are patterns, so write one path for each"
    );
}

#[test]
fn holds_twenty_paths_of_255_bytes() {
    let long = |bytes: usize| "é".repeat(bytes / 2) + &"a".repeat(bytes % 2);
    assert!(DeployPaths::parse(&long(255)).is_ok());
    assert!(DeployPaths::parse(&format!("!{}/", long(254))).is_ok());
    for over in [long(256), format!("!{}", long(255))] {
        let refused = DeployPaths::parse(&over).unwrap_err();
        assert!(matches!(&refused, DeployPathsError::TooLong(name) if name.ends_with("é…")), "{refused}");
    }
    let many = |n: usize| (1..=n).map(|n| format!("p{n}")).collect::<Vec<_>>().join(",");
    assert_eq!(paths(&(many(20) + ",p1")).paths().len(), 20, "one given twice is one");
    assert_eq!(DeployPaths::parse(&many(21)), Err(DeployPathsError::TooMany("p21".to_owned())));
}

#[test]
fn says_whether_a_changed_file_is_on_the_list() {
    for (list, file, counts) in [
        ("package.json", "package.json", true),
        ("package.json", "web/package.json", false),
        ("services/webhooks", "services/webhooks/src/a.ts", true),
        ("services/webhooks", "services/webhooks-old/a.ts", false),
        ("services/webhooks/**", "services/webhooks/src/a.ts", true),
        ("services/webhooks/**", "services/webhooks-old/a.ts", false),
        // A submodule: git names it as a file.
        ("services/webhooks", "services/webhooks", true),
        ("services/webhooks/**", "services/webhooks", true),
        ("webhooks", "services/webhooks/a.ts", false),
        ("**/*.md", "README.md", true),
        ("**/*.md", "docs/a/b.md", true),
        ("**/*.md", "docs/a/b.mdx", false),
        ("*.json", "package.json", true),
        ("*.json", "apps/web/package.json", false),
        ("*", "README.md", true),
        ("*", "docs/a.md", false),
        ("**", "docs/a.md", true),
        ("packages/**/src/*.ts", "packages/src/a.ts", true),
        ("packages/**/src/*.ts", "packages/a/b/src/a.ts", true),
        ("packages/**/src/*.ts", "packages-old/src/a.ts", false),
        ("packages/**/src/*.ts", "packages/a/src/b/a.ts", false),
        ("packages/*/src", "packages/a/src/b/a.ts", true),
        ("packages/*/src", "packages/a/b/src/a.ts", false),
        ("packages/*", "packages/a.ts", true),
        ("packages/*", "packages/a/b.ts", false),
        ("app/[slug]/page.tsx", "app/[slug]/page.tsx", true),
        ("app/[slug]/page.tsx", "app/s/page.tsx", false),
        ("Web", "web/a.ts", false),
        ("apps/web, !**/*.md", "apps/web/README.md", false),
        ("!**/*.md, apps/web", "apps/web/README.md", false),
        ("apps/web, !**/*.md", "apps/web/a.ts", true),
        ("apps/web, !**/*.md", "apps/api/a.ts", false),
        ("!docs", "docs/a.md", false),
        ("!docs", "apps/web/a.ts", true),
        ("!docs, !*.md", "README.md", false),
        ("", "anything", true),
    ] {
        assert_eq!(paths(list).counts(&[file]), counts, "{list:?} on {file}");
    }
}

#[test]
fn one_file_on_the_list_is_enough_and_only_an_empty_list_counts_a_push_of_none() {
    let list = paths("apps/web, !**/*.md");
    assert!(list.counts(&["docs/a.md", "apps/web/README.md", "apps/web/a.ts"]));
    assert!(!list.counts(&["docs/a.ts", "apps/web/README.md"]), "no one file is both named and not left out");
    let none: [&str; 0] = [];
    assert!(paths("").counts(&none));
    assert!(!list.counts(&none) && !paths("!docs").counts(&none));
}

#[test]
fn a_kept_list_nobody_can_read_counts_every_push() {
    for kept in [vec!["web", "src/?.ts"], vec!["/web"], vec!["web/"], vec!["a,b"], vec!["web", ""], vec!["!"]]
    {
        let kept: Vec<String> = kept.into_iter().map(str::to_owned).collect();
        let read = DeployPaths::from_kept(&kept);
        assert!(read.counts(&["docs/a.md"]), "{kept:?}");
        assert_eq!(read, DeployPaths::default());
    }
}

#[test]
fn says_why_a_push_is_skipped() {
    let sha = "1a2b3c4d5e6f7a8b9c0d1a2b3c4d5e6f7a8b9c0d";
    for (list, why) in [
        ("services/webhooks/**", "`services/webhooks/**`"),
        ("web, !docs, api", "`web`, `!docs`, `api`"),
        ("a, b, c, d", "`a`, `b`, `c` and 1 more"),
        ("a, b, c, d, e", "`a`, `b`, `c` and 2 more"),
    ] {
        let said = format!("deploy paths: nothing changed under {why} since 1a2b3c4");
        assert_eq!(paths(list).skip_reason(sha), said);
    }
}

proptest! {
    /// What is kept has to read back as itself, or it would be taken for a list nobody can read.
    #[test]
    fn every_list_that_is_read_reads_back_as_itself(text in r"[ab!/ ,.*\u{a0}\t]{0,16}") {
        if let Ok(read) = DeployPaths::parse(&text) {
            prop_assert_eq!(&DeployPaths::from_kept(read.paths()), &read);
            prop_assert_eq!(DeployPaths::parse(&read.to_string()), Ok(read));
        }
    }
}
