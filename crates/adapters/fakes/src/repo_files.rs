use std::collections::BTreeMap;

use weft_ports::RepoFiles;

/// A repository checkout in memory: paths to contents.
#[derive(Debug, Clone, Default)]
pub struct MemoryFiles(BTreeMap<String, Vec<u8>>);

impl MemoryFiles {
    pub fn new(files: &[(&str, &str)]) -> Self {
        Self(files.iter().map(|(path, text)| ((*path).to_owned(), text.as_bytes().to_vec())).collect())
    }
}

impl RepoFiles for MemoryFiles {
    fn read(&self, path: &str) -> Option<Vec<u8>> {
        self.0.get(path).cloned()
    }

    fn exists(&self, path: &str) -> bool {
        let dir = format!("{}/", path.trim_end_matches('/'));
        self.0.contains_key(path) || self.0.keys().any(|file| file.starts_with(&dir))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn knows_files_and_the_directories_that_hold_them() {
        let files = MemoryFiles::new(&[(".vercel/output/config.json", "{}")]);
        assert_eq!(files.read(".vercel/output/config.json"), Some(b"{}".to_vec()));
        assert!(files.exists(".vercel/output") && files.exists(".vercel/output/config.json"));
        assert!(!files.exists(".vercel/out") && files.read("missing").is_none());
    }
}
