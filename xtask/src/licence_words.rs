//! Static gate: no copy that weft.sh or this repository's readers see calls Weft open source. It is open code,
//! source-available under FSL-1.1-ALv2 (specs/features/site/pages.feature). The site's own scenario reads the pages as
//! a visitor gets them; the files are read here, in the pre-commit hook and CI's lint leg, so a decision or a runbook
//! that says it is refused in seconds and needs no build of the site.

use std::path::Path;

const FOLDERS: [&str; 4] = ["web/site/src/", "web/dashboard/src/", "docs/", "skills/"];
const FILES: [&str; 4] = ["README.md", "CONTRIBUTING.md", "CLAUDE.md", "ROADMAP.md"];
const KINDS: [&str; 9] = [".ts", ".tsx", ".astro", ".mjs", ".js", ".md", ".txt", ".json", ".svg"];

/// Whether `file` is copy: words a visitor or a reader of the repository meets.
pub(crate) fn read(file: &str) -> bool {
    FILES.contains(&file)
        || (FOLDERS.iter().any(|folder| file.starts_with(folder))
            && KINDS.iter().any(|kind| file.ends_with(kind)))
}

pub(crate) fn shape(root: &Path, files: &[String]) -> Vec<String> {
    let mut problems = Vec::new();
    for file in files.iter().filter(|file| read(file)) {
        let Ok(text) = std::fs::read_to_string(root.join(file)) else { continue };
        for (at, line) in text.lines().enumerate().filter(|(_, line)| says_open_source(line)) {
            let line = line.trim();
            problems.push(format!(
                "{file}:{}: calls Weft open source; say \"open code\" (source-available, FSL-1.1-ALv2): {line}",
                at + 1
            ));
        }
    }
    problems
}

/// "Open source" in any case, its words apart by spaces or hyphens of any kind and number.
fn says_open_source(line: &str) -> bool {
    let line = line.to_lowercase();
    line.match_indices("open").any(|(at, open)| {
        let after = line.get(at + open.len()..).unwrap_or_default();
        let next = after.trim_start_matches(|c: char| c.is_whitespace() || c == '-');
        next.len() < after.len() && next.starts_with("source")
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn finds_the_words_however_they_are_spaced() {
        // Put together here: this file is not copy, but a reader greps for the words.
        for between in [" ", "-", "  ", "\u{a0}", " - "] {
            assert!(says_open_source(&format!("Weft is Open{between}Source.")), "{between:?}");
        }
        for line in
            ["open code, source-available", "opensource.org", "reopen sources", "an open port's source"]
        {
            assert_eq!(says_open_source(line), line == "reopen sources", "{line}");
        }
    }

    #[test]
    fn reads_what_a_visitor_or_a_reader_meets_the_decisions_with_it() {
        let words = concat!("the open", "-source label");
        let root = weft_temp("licence-words");
        std::fs::create_dir_all(root.join("docs/decisions")).unwrap();
        std::fs::write(root.join("docs/decisions/0213-x.md"), format!("# X\n\nDo not use {words}.\n"))
            .unwrap();
        let found = shape(&root, &["docs/decisions/0213-x.md".to_owned()]);
        assert_eq!(found.len(), 1);
        assert!(found[0].starts_with("docs/decisions/0213-x.md:3: "), "{found:?}");
        for copy in
            ["README.md", "web/site/src/content.ts", "web/site/src/pages/llms.txt.ts", "skills/weft/SKILL.md"]
        {
            assert!(read(copy), "{copy}");
        }
        assert!(!read("web/site/tests/steps/licence.ts") && !read("crates/domain/src/lib.rs"));
    }

    fn weft_temp(label: &str) -> std::path::PathBuf {
        let dir = std::env::temp_dir().join(format!("xtask-{label}-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        dir
    }
}
