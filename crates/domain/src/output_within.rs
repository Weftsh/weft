//! Where a static site's build leaves its files when its preset can say so only once the build has run, as Vercel's
//! `getOutputDirName` finds them for Docusaurus, Angular and Polymer: a folder inside the output directory the preset
//! names, which the build named after the project.

use serde::{Deserialize, Serialize};

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum OutputWithin {
    /// The one folder the output directory holds, when it holds nothing else (Docusaurus).
    OnlyFolder,
    /// The same, or the `browser` folder inside it where there is one (Angular, whose builds from 17 put the site
    /// there and the server beside it).
    OnlyFolderOrBrowser,
    /// Its first entry with no dot in its name (Polymer, whose builds are named folders beside `polymer.json`).
    FirstUndotted,
}

impl OutputWithin {
    /// The folder to serve: `base`, or one inside it, as the build left them. `list` names what a folder holds,
    /// sorted, and nothing for a folder that is not there (or a file).
    pub fn resolve(self, base: &str, list: impl Fn(&str) -> Vec<String>) -> String {
        let entries = list(base);
        let inside = |name: &str| format!("{base}/{name}");
        match self {
            Self::OnlyFolder | Self::OnlyFolderOrBrowser => {
                let [only] = entries.as_slice() else { return base.to_owned() };
                let folder = inside(only);
                if list(&folder).is_empty() {
                    return base.to_owned();
                }
                let browser = format!("{folder}/browser");
                if self == Self::OnlyFolderOrBrowser && !list(&browser).is_empty() { browser } else { folder }
            }
            Self::FirstUndotted => entries
                .iter()
                .find(|name| !name.contains('.'))
                .map_or_else(|| base.to_owned(), |name| inside(name)),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// What a build left: each folder and what it holds.
    fn left(tree: &'static [(&'static str, &'static [&'static str])]) -> impl Fn(&str) -> Vec<String> {
        |dir: &str| {
            tree.iter()
                .find(|(path, _)| *path == dir)
                .map(|(_, names)| names.iter().map(|name| (*name).to_owned()).collect())
                .unwrap_or_default()
        }
    }

    #[test]
    fn takes_the_one_folder_a_docusaurus_build_leaves() {
        let tree = left(&[("build", &["site"]), ("build/site", &["index.html"])]);
        assert_eq!(OutputWithin::OnlyFolder.resolve("build", tree), "build/site");
    }

    #[test]
    fn keeps_the_output_directory_that_holds_more_than_one_thing_or_a_lone_file() {
        let many = left(&[("build", &["assets", "index.html"]), ("build/assets", &["a.js"])]);
        assert_eq!(OutputWithin::OnlyFolder.resolve("build", many), "build");
        let file = left(&[("build", &["index.html"])]);
        assert_eq!(OutputWithin::OnlyFolderOrBrowser.resolve("build", file), "build");
        let nothing = left(&[]);
        assert_eq!(OutputWithin::OnlyFolder.resolve("build", nothing), "build");
    }

    #[test]
    fn takes_an_angular_projects_browser_folder_where_it_has_one() {
        let new = left(&[
            ("dist", &["shop"]),
            ("dist/shop", &["browser", "server"]),
            ("dist/shop/browser", &["index.html"]),
        ]);
        assert_eq!(OutputWithin::OnlyFolderOrBrowser.resolve("dist", new), "dist/shop/browser");
        let old = left(&[("dist", &["shop"]), ("dist/shop", &["index.html"])]);
        assert_eq!(OutputWithin::OnlyFolderOrBrowser.resolve("dist", old), "dist/shop");
    }

    #[test]
    fn takes_polymers_first_named_build() {
        let tree = left(&[("build", &["es5-bundled", "polymer.json"])]);
        assert_eq!(OutputWithin::FirstUndotted.resolve("build", tree), "build/es5-bundled");
        let dotted = left(&[("build", &["polymer.json"])]);
        assert_eq!(OutputWithin::FirstUndotted.resolve("build", dotted), "build");
    }
}
