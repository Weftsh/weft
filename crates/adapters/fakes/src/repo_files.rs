use std::collections::BTreeMap;
use std::sync::Arc;

use weft_ports::RepoFiles;

/// A repository checkout in memory: paths to contents, read from one of its folders (its top, unless made with
/// `in_folder`).
#[derive(Debug, Clone, Default)]
pub struct MemoryFiles {
    files: Arc<BTreeMap<String, Vec<u8>>>,
    /// The folder read from, as a path in the checkout: empty for its top.
    folder: String,
}

impl MemoryFiles {
    pub fn new(files: &[(&str, &str)]) -> Self {
        let files = files.iter().map(|(path, text)| ((*path).to_owned(), text.as_bytes().to_vec())).collect();
        Self { files: Arc::new(files), folder: String::new() }
    }

    /// Files whose contents are any bytes, as a repository may hold them: not UTF-8, say.
    pub fn from_bytes(files: &[(&str, &[u8])]) -> Self {
        let files = files.iter().map(|(path, bytes)| ((*path).to_owned(), bytes.to_vec())).collect();
        Self { files: Arc::new(files), folder: String::new() }
    }

    /// The checkout `files`, read from its folder `folder` (a monorepo's app), with the folders above as parents.
    pub fn in_folder(files: &[(&str, &str)], folder: &str) -> Self {
        Self { folder: folder.trim_matches('/').to_owned(), ..Self::new(files) }
    }

    /// `path` as a path in the checkout.
    fn at(&self, path: &str) -> String {
        if self.folder.is_empty() { path.to_owned() } else { format!("{}/{path}", self.folder) }
    }
}

impl RepoFiles for MemoryFiles {
    fn read(&self, path: &str) -> Option<Vec<u8>> {
        self.files.get(&self.at(path)).cloned()
    }

    fn exists(&self, path: &str) -> bool {
        let path = self.at(path);
        let dir = format!("{}/", path.trim_end_matches('/'));
        self.files.contains_key(&path) || self.files.keys().any(|file| file.starts_with(&dir))
    }

    fn list(&self, dir: &str) -> Vec<String> {
        let prefix = format!("{}/", self.at(dir).trim_end_matches('/'));
        let mut names: Vec<String> = self
            .files
            .keys()
            .filter_map(|file| file.strip_prefix(&prefix))
            .filter_map(|rest| rest.split('/').next())
            .map(str::to_owned)
            .collect();
        names.dedup();
        names
    }

    fn parent(&self) -> Option<Box<dyn RepoFiles + '_>> {
        if self.folder.is_empty() {
            return None;
        }
        let above = self.folder.rsplit_once('/').map_or("", |(above, _)| above).to_owned();
        Some(Box::new(Self { files: Arc::clone(&self.files), folder: above }))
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
        let output = MemoryFiles::new(&[
            ("o/functions/fn.func/index.js", ""),
            ("o/functions/api/a.func/x", ""),
            ("o/config.json", ""),
        ]);
        assert_eq!(output.list("o/functions"), ["api", "fn.func"]);
        assert_eq!(output.list("o"), ["config.json", "functions"]);
    }

    #[test]
    fn reads_an_app_s_folder_and_each_folder_above_it_up_to_the_top() {
        let checkout = [("pnpm-lock.yaml", "top"), ("apps/lock", "apps"), ("apps/web/package.json", "{}")];
        let web = MemoryFiles::in_folder(&checkout, "apps/web");
        assert_eq!(web.read("package.json"), Some(b"{}".to_vec()));
        assert!(web.read("pnpm-lock.yaml").is_none() && !web.exists("apps"));
        let apps = web.parent().expect("apps is above apps/web");
        assert_eq!(apps.read("lock"), Some(b"apps".to_vec()));
        assert_eq!(apps.list("web"), ["package.json"]);
        let top = apps.parent().expect("the top is above apps");
        assert_eq!(top.read("pnpm-lock.yaml"), Some(b"top".to_vec()));
        assert!(top.parent().is_none(), "nothing is above the checkout's top");
        assert!(MemoryFiles::new(&checkout).parent().is_none());
    }
}
