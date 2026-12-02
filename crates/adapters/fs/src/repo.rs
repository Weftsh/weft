//! `RepoFiles` over a checked-out repository on disk.

use std::path::{Component, Path, PathBuf};

use weft_ports::RepoFiles;

/// A checkout. Paths that would leave it (absolute, or through `..`) read as missing.
#[derive(Debug, Clone)]
pub struct FsRepo {
    root: PathBuf,
}

impl FsRepo {
    pub fn new(root: impl Into<PathBuf>) -> Self {
        Self { root: root.into() }
    }

    fn inside(&self, path: &str) -> Option<PathBuf> {
        let relative = Path::new(path);
        relative.components().all(|c| matches!(c, Component::Normal(_))).then(|| self.root.join(relative))
    }
}

impl RepoFiles for FsRepo {
    fn read(&self, path: &str) -> Option<Vec<u8>> {
        self.inside(path).filter(|p| p.is_file()).and_then(|p| std::fs::read(p).ok())
    }

    fn exists(&self, path: &str) -> bool {
        self.inside(path).is_some_and(|p| p.exists())
    }

    fn list(&self, dir: &str) -> Vec<String> {
        let Some(dir) = self.inside(dir) else { return Vec::new() };
        let mut names: Vec<String> = std::fs::read_dir(dir)
            .into_iter()
            .flatten()
            .flatten()
            .filter_map(|entry| entry.file_name().into_string().ok())
            .collect();
        names.sort();
        names
    }
}

#[cfg(test)]
mod tests {
    use weft_testkit::TempDir;

    use super::*;

    #[test]
    fn reads_files_inside_the_checkout_and_nothing_outside_it() {
        let dir = TempDir::new("fs-repo");
        std::fs::create_dir_all(dir.path().join(".vercel/output")).unwrap();
        std::fs::write(dir.path().join("vercel.json"), "{}").unwrap();
        let repo = FsRepo::new(dir.path());
        assert_eq!(repo.read("vercel.json"), Some(b"{}".to_vec()));
        assert!(repo.exists(".vercel/output") && !repo.exists("missing"));
        assert_eq!(repo.read(".vercel/output"), None, "a directory is not a file");
        assert_eq!(repo.list(".vercel"), ["output"]);
        assert!(repo.list("../etc").is_empty(), "nothing outside the checkout");
        assert_eq!(repo.read("../etc/passwd"), None);
        assert_eq!(repo.read("/etc/passwd"), None);
    }
}
