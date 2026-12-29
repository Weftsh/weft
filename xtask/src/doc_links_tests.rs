use super::*;
use crate::temp_folder::TempFolder;

/// What is refused of `text` as `docs/working/a.md`, beside a few files it can lead to.
fn refused(text: &str) -> Vec<String> {
    let root = TempFolder::new("doc-links");
    let files = [
        ("README.md", "# Weft\n\n## Quick start\n"),
        ("docs/guide.md", GUIDE),
        ("docs/a (new) one.md", "# One\n"),
        ("docs/pictures/x.svg", "<svg/>"),
        ("xtask/src/main.rs", "fn main() {}\n"),
        ("docs/working/a.md", text),
    ];
    for (file, text) in files {
        let at = root.join(file);
        std::fs::create_dir_all(at.parent().unwrap()).unwrap();
        std::fs::write(at, text).unwrap();
    }
    shape(&root, &files.map(|(file, _)| file.to_owned()))
}

const GUIDE: &str = "\
# The guide

## Going back

### Going back

## `weft logs <app>`, and _its_ `last_line`

## See [the *other* one](working/a.md) ![drawn](pictures/x.svg) & more: 1.5 <b>é</b>

## Closed ##
#No heading

Drawn under
---

> ## Quoted

<a id=\"kept-name\"></a>
## Its new name

It was `<a id=\"in-code\">` and \\<a id=\"escaped\">.

```sh
# in a block
<a id=\"in-a-fence\"></a>
```
";

fn is_refused(text: &str, line: usize, says: &str) {
    let found = refused(text);
    assert_eq!(found.len(), 1, "{text}: {found:?}");
    assert!(found[0].starts_with(&format!("docs/working/a.md:{line}: ")), "{text}: {found:?}");
    assert!(found[0].contains(says), "{text}: {found:?}");
}

#[test]
fn refuses_a_link_to_what_is_not_there() {
    for (link, says) in [
        // As #2038 found it: written from the root.
        (
            "[`docs/guide.md`](docs/guide.md)",
            "`docs/guide.md` leads nowhere: git has no docs/working/docs/guide.md",
        ),
        ("[a](../gone.md)", "git has no docs/gone.md"),
        ("[a](../Guide.md)", "git has no docs/Guide.md"),
        ("[a](../gone.md#going-back)", "git has no docs/gone.md"),
        ("[a](/gone.md \"titled\")", "git has no gone.md"),
        ("[a](<../a gone.md>)", "git has no docs/a gone.md"),
        ("[a](../gone/)", "git has no docs/gone"),
        ("[a](../../../weft/README.md)", "up out of the repository"),
        ("[a]()", "names nothing"),
        ("![a](../pictures/gone.svg)", "git has no docs/pictures/gone.svg"),
        ("[![a](../pictures/gone.svg)](../guide.md)", "gone.svg"),
        ("[![a](../pictures/x.svg)](../gone.md)", "gone.md"),
        ("![a](../pictures/gone.svg?raw=true)", "git has no docs/pictures/gone.svg ("),
        ("[a](../gone.md?plain=1#L10)", "git has no docs/gone.md ("),
        ("[a](../guide.md?raw=true#L10)", "no heading of docs/guide.md makes the section `L10`"),
        ("[a](../a (new) one.md)", "write a space in a target as `%20`"),
    ] {
        is_refused(&format!("# A\n\nSee {link}.\n"), 3, says);
        is_refused(&format!("# A\n\n- one `b`\n  two\n- see\n  {link}\n"), 6, says);
        is_refused(&format!("> | a | b |\n> |---|---|\n> | ` | {link} |\n> | ` | c |\n"), 3, says);
        is_refused(&format!("```sh\n[a](b)\n```\n{link}\n"), 4, says);
    }
    is_refused("See [the words\nof it](\n../gone.md).\n", 2, "git has no docs/gone.md");
}

#[test]
fn passes_a_link_that_leads_somewhere() {
    for link in [
        "[a](../guide.md)",
        "[a](../guide.md 'titled')",
        "[a](./../guide.md)",
        "[a](/docs/guide.md)",
        "[a](../a%20(new)%20one.md)",
        "[a](<../a (new) one.md>)",
        "[a](../../README.md#quick-start)",
        "[a](../../xtask/src/main.rs#L1)",
        "[a](..)",
        "[a](../../)",
        "[a](../../#quick-start)",
        "![a](../pictures/x.svg)",
        "![a](../pictures/x.svg?raw=true)",
        "[a](../guide.md?plain=1#L10)",
        "[a](../guide.md?raw=true&plain=1#L10-L12)",
        "[a](#a)",
        "[a](#)",
        "[a](https://weft.sh/gone#gone)",
        "[a](HTTP://weft.sh)",
        "[a](mailto:a@example.com)",
    ] {
        assert_eq!(refused(&format!("# A\n\nSee {link}.\n")), Vec::<String>::new(), "{link}");
    }
}

#[test]
fn refuses_a_section_that_no_heading_makes() {
    for section in [
        "gone",
        "Going-back",
        "going-back-2",
        "no-heading",
        "in-a-block",
        "closed-",
        "Kept-name",
        "in-code",
        "escaped",
        "in-a-fence",
    ] {
        is_refused(
            &format!("[a](../guide.md#{section})\n"),
            1,
            &format!("no heading of docs/guide.md makes the section `{section}`"),
        );
    }
    is_refused("# A\n\n[a](#b)\n", 3, "no heading of docs/working/a.md makes the section `b`");
    is_refused("[a](../../#gone)\n", 1, "no heading of README.md");
    is_refused("[a](..#gone)\n", 1, "no heading of docs/README.md");
}

#[test]
fn names_a_section_as_github_does() {
    for section in [
        "the-guide",
        "going-back",
        // The second of one name.
        "going-back-1",
        "weft-logs-app-and-its-last_line",
        "see-the-other-one---more-15-é",
        "see-the-other-one---more-15-%C3%A9",
        "closed",
        "drawn-under",
        "quoted",
        // A heading that was renamed, and kept its old name for the links to it.
        "kept-name",
        "its-new-name",
    ] {
        assert_eq!(refused(&format!("[a](../guide.md#{section})\n")), Vec::<String>::new(), "{section}");
    }
}

#[test]
fn passes_over_what_is_code() {
    for text in [
        "```md\n[a](gone.md)\n```\n",
        "- so:\n\n    ~~~~ md\n    [a](gone.md)\n    ~~~\n    ```\n    [a](gone.md)\n    ~~~~\n",
        "> ```\n> [a](gone.md)\n>\n> [a]: gone.md\n> ```\n",
        "It is `[a](gone.md)`, and ``[`a`](gone.md)``.\n",
        "It is `[a]\n(gone.md) [a](gone.md)` over two lines.\n",
        "It is \\[a\\](gone.md).\n",
        "The list `a[0]`(gone.md), `[a]`: gone.md\n",
    ] {
        assert_eq!(refused(text), Vec::<String>::new(), "{text}");
    }
    // A mark that nothing closes, one behind a backslash, and three that open no block.
    is_refused("It's a ` and [a](gone.md)\n", 1, "gone.md");
    is_refused("It's \\` and [a](gone.md) `\n", 1, "gone.md");
    is_refused("```a``` and\n[a](gone.md)\n", 2, "gone.md");
}

/// Each of these passed until #2100, as the fence hid all that came after it.
#[test]
fn reads_on_where_a_fence_ends_as_github_does() {
    for (text, line) in [
        ("    ```\n\n[a](gone.md)\n", 3),
        ("    ```\n[a](gone.md) ```\n", 2),
        ("\t```\n\n[a](gone.md)\n", 3),
        ("Words\n    ```\n[a](gone.md)\n", 3),
        ("- a\n\n      ```\n\n  [a](gone.md)\n", 5),
        ("> ```\n> code\n\n[a](gone.md)\n", 4),
        ("> ```\n> code\n[a](gone.md)\n", 3),
        ("- ```\n  code\n\n[a](gone.md)\n", 4),
        ("- ```\n  code\n- [a](gone.md)\n", 3),
        ("10. so:\n\n    ```\n    code\n\n   [a](gone.md)\n", 6),
        ("> - ```\n>   code\n>\n> [a](gone.md)\n", 4),
        // A line of three that is too far in to close it, or has words behind it.
        ("```\n    ```\n``` sh\n[a](b)\n```\n[a](gone.md)\n", 6),
        // What only looks like an item: a rule, and a number inside a paragraph.
        ("- - -\n    ```\n\n[a](gone.md)\n", 4),
        ("In\n2026. ```\n[a](gone.md)\n", 3),
    ] {
        is_refused(text, line, "git has no docs/working/gone.md");
    }
    for text in [
        "> ```\n> [a](gone.md)\n> ```\n",
        "- ```\n  [a](gone.md)\n\n  [a](gone.md)\n  ```\n",
        "10. so\n\n    ```\n    [a](gone.md)\n    ```\n",
        "-\tso\n\n\t```\n\t[a](gone.md)\n\t```\n",
        "10. so\nand on\n    ```\n    [a](gone.md)\n    ```\n",
        "> 1. so\n>\n>    ```\n>    [a](gone.md)\n>    ```\n",
        "So:\n\n    [a](gone.md)\n\n    [a](gone.md)\n",
    ] {
        assert_eq!(refused(text), Vec::<String>::new(), "{text}");
    }
}

/// A footnote holds what stands four columns in, wherever its own mark stands.
#[test]
fn reads_all_that_a_footnote_holds() {
    for (text, line) in [
        ("Words.[^1]\n\n[^1]: A note.\n\n    More: [a](gone.md)\n", 5),
        ("Words.[^1]\n\n   [^1]: a\n\n    [a](gone.md)\n", 5),
        ("Words.[^1]\n[^1]: a\n\n    [a](gone.md)\n", 4),
        ("Words.[^1]\n\n- [^1]: a\n\n      [a](gone.md)\n", 5),
        ("Words.[^1]\n\n[^1]:      [a](gone.md)\n", 3),
        ("Words.[^1]\n\n[^1]: ```\n    code\n\n[a](gone.md)\n", 6),
    ] {
        is_refused(text, line, "git has no docs/working/gone.md");
    }
    for text in [
        "Words.[^1]\n\n[^1]: a\n\n        [a](gone.md)\n",
        "Words.[^1]\n\n[^1]: a\n\n    ```\n    [a](gone.md)\n    ```\n",
        "Words.[^a b]\n\n[^a b]: a\n\n    [a](gone.md)\n",
    ] {
        assert_eq!(refused(text), Vec::<String>::new(), "{text}");
    }
}

/// A fence that begins an item on a line of its own, which the reader written by hand took for one that is open.
#[test]
fn reads_on_after_a_fence_under_an_empty_item() {
    is_refused("-\n\n    ```\n\n  [a](gone.md)\n", 5, "git has no docs/working/gone.md");
}

/// Where the parser by itself takes for code what GitHub shows as a link (#2141).
#[test]
fn reads_items_tabs_and_declarations_as_github_does() {
    for (text, line) in [
        // The mark of a task with nothing behind it is the item's first words.
        ("- [x]\n      [a](gone.md)\n", 2),
        ("1. [x]\n\n    [a](gone.md)\n", 3),
        ("> - [ ]\n\t[a](gone.md)\n", 2),
        // Spaces keep an empty item open, where a line of nothing ends it.
        ("-\n  \n  ```\n[a](gone.md)\n", 4),
        ("-\n\t\n  ```\n[a](gone.md)\n", 4),
        ("-\r\n  \r\n  ```\r\n[a](gone.md)\r\n", 4),
        ("-\n  \n    [a](gone.md)\n", 3),
        ("10.\n    \n    \n       [a](gone.md)\n", 4),
        ("> -\n>   \n>   ```\n> [a](gone.md)\n", 4),
        // A tab reaches to the next fourth column of the line, also behind a mark.
        (">\n\t>~~~\n>[a](gone.md)\n", 3),
        ("Words.[^1]\n\n[^1]: 1.  \t[a](gone.md)\n", 3),
        // Only a capital behind `<!` begins HTML.
        ("<!doctype html>\n    [a](gone.md)\n", 2),
        ("> <!x\n    [a](gone.md)\n", 2),
        // A page break is a word, which the line below it goes on from.
        ("\u{c}\n    [a](gone.md)\n", 2),
        ("-\n  \u{b}\n      [a](gone.md)\n", 3),
    ] {
        is_refused(text, line, "git has no docs/working/gone.md");
    }
    for text in [
        "-\n\n  ```\n[a](gone.md)\n  ```\n",
        "-\n \n  ```\n[a](gone.md)\n  ```\n",
        "-\n  \n\n  ```\n[a](gone.md)\n  ```\n",
        "- [x] so\n\n      [a](gone.md)\n",
        "- so\n\n\t\t[a](gone.md)\n",
        "<!DOCTYPE html>\n    [a](gone.md)\n",
    ] {
        assert_eq!(refused(text), Vec::<String>::new(), "{text}");
    }
}

/// A space that does not break is a word to GitHub, and a line of marks is not always an item (#2141).
#[test]
fn keeps_each_place_under_what_only_looks_like_an_empty_item() {
    for text in [
        "-\n  \u{a0}\n\n## Top\n\n<a id=\"old-name\"></a>\n\n[s](#old-name) [t](#top)\n",
        "-\n  \u{a0}\u{a0}\u{a0}\u{a0}\n\nSo `a[0](b)` is code.\n",
        "-\n  \u{3000}\u{3000}\n\nSo `a[0](b)` is code.\n",
        "-\u{a0}\n   \n    [a](gone.md)\n",
        ")\n  \n    [a](gone.md)\n",
        "+-\n   \n    [a](gone.md)\n",
        "words\n    -\n      \n    [a](gone.md)\n",
        "- [b]:\n  ../guide.md\n  \n      [a](gone.md)\n",
    ] {
        let said = refused(text);
        assert!(
            !said.iter().any(|said| said.contains("](`") || said.contains("nowhere")),
            "{text}: {said:?}"
        );
    }
    let shifted = format!("-\n  {}\n\nwords\nwords\n[a](gone.md)\nmore\nmore\n", "\u{a0}".repeat(12));
    is_refused(&shifted, 6, "git has no docs/working/gone.md");
}

/// GitHub shows each of these as it is written, so nobody can follow it.
#[test]
fn refuses_what_only_looks_like_a_link() {
    for (text, line) in [
        ("<div>\n[a](gone.md)\n</div>\n", 2),
        ("<div>\n[a](../guide.md)\n</div>\n", 2),
        ("<!-- [a](gone.md) -->\n", 1),
        ("Words <b title=\"[a](gone.md)\">b</b>\n", 1),
        ("[a [b](../guide.md)\nc](gone.md)\n", 2),
        ("[a](../guide.md \"[b](gone.md)\")\n", 1),
        ("\\\\[a](\n\ngone.md)\n", 1),
    ] {
        is_refused(text, line, "GitHub reads no link at this `](`");
    }
    for text in ["<div>\n\n[a](../guide.md)\n\n</div>\n", "[a \\](b `](` c](../guide.md)\n"] {
        assert_eq!(refused(text), Vec::<String>::new(), "{text}");
    }
}

/// A release's lines stay as they are (`changelog_gate.rs`), so the way out is where the link leads.
#[test]
fn says_what_to_do_where_the_changelog_leads_nowhere() {
    let root = TempFolder::new("doc-links-changelog");
    let text = "- [a](guide.md#gone)\n- [b](moved.md)\n- [c](guide.md#kept)\n";
    std::fs::write(root.join("CHANGELOG.md"), text).unwrap();
    std::fs::write(root.join("guide.md"), "<a id=\"kept\"></a>\n\n## New\n\n[a](#gone)\n").unwrap();
    let found = shape(&root, &["CHANGELOG.md".to_owned(), "guide.md".to_owned()]);
    assert_eq!(found.len(), 3, "{found:?}");
    for (found, line) in found.iter().zip(1..=2) {
        assert!(found.starts_with(&format!("CHANGELOG.md:{line}: ")), "{found}");
        assert!(found.contains("`<a id=\"…\"></a>`") && found.contains("leave a stub"), "{found}");
    }
    assert!(found[2].starts_with("guide.md:5: ") && !found[2].contains("stub"), "{found:?}");
}

#[test]
fn refuses_a_link_whose_target_stands_below() {
    for (text, line) in [
        ("See [the guide][guide].\n\n[guide]: ../guide.md\n", 3),
        ("See [guide].\n\n  [guide]: <../guide.md> \"titled\"\n", 3),
        ("> [the guide]:\n> ../guide.md\n", 2),
        ("- [guide]: https://weft.sh\n", 1),
        // Under a paragraph GitHub shows it as it is written, and what names it is no link.
        ("See [the guide][guide].\n[guide]: ../guide.md\n", 2),
        ("> 1. So\n> [guide]: ../guide.md\n", 2),
    ] {
        is_refused(text, line, "write `[words](target)`");
    }
    for text in
        ["Seen[^1].\n\n[^1]: there\n", "- [ ]: one\n", "[Note]: this is no target\n", "```\n[b]: c\n```\n"]
    {
        assert_eq!(refused(text), Vec::<String>::new(), "{text}");
    }
}

#[test]
fn says_which_file_it_cannot_read() {
    let root = TempFolder::new("doc-links-bytes");
    std::fs::write(root.join("a.md"), b"[a](b.md) \xff").unwrap();
    let found = shape(&root, &["a.md".to_owned(), "deleted.md".to_owned()]);
    assert!(found.len() == 1 && found[0].starts_with("a.md: its links cannot be read"), "{found:?}");
}

/// The repository as it is, which `cargo xtask check` reads at every change too.
#[test]
fn every_link_of_this_repository_leads_somewhere() {
    let root = crate::own_tree::whole();
    assert_eq!(shape(root, &crate::scan::repo_files(root).unwrap()), Vec::<String>::new());
}
