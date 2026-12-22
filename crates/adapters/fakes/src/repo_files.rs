use std::collections::{BTreeMap, BTreeSet};
use std::sync::{Arc, OnceLock};

use weft_ports::{ConfigError, LARGEST_REPO_FILE, RepoFiles};

/// A repository checkout in memory: paths to contents, read from one of its folders (its top, unless made with
/// `in_folder`).
#[derive(Debug, Clone, Default)]
pub struct MemoryFiles {
    files: Arc<BTreeMap<String, Vec<u8>>>,
    /// The folder read from, as a path in the checkout: empty for its top.
    folder: String,
    /// Links out of the checkout, as paths in it.
    leading_out: Arc<BTreeSet<String>>,
    /// The first file asked for that is too large to read, or a link out.
    unread: Arc<OnceLock<ConfigError>>,
}

impl MemoryFiles {
    pub fn new(files: &[(&str, &str)]) -> Self {
        let files = files.iter().map(|(path, text)| ((*path).to_owned(), text.as_bytes().to_vec())).collect();
        Self { files: Arc::new(files), ..Self::default() }
    }

    /// Files whose contents are any bytes, as a repository may hold them: not UTF-8, say.
    pub fn from_bytes(files: &[(&str, &[u8])]) -> Self {
        let files = files.iter().map(|(path, bytes)| ((*path).to_owned(), bytes.to_vec())).collect();
        Self { files: Arc::new(files), ..Self::default() }
    }

    /// The same checkout with a link at each of `paths` that leads out of it.
    pub fn with_links_out(self, paths: &[&str]) -> Self {
        Self { leading_out: Arc::new(paths.iter().map(|path| (*path).to_owned()).collect()), ..self }
    }

    /// The same checkout read from its folder `folder`.
    pub fn from_folder(self, folder: &str) -> Self {
        Self { folder: folder.trim_matches('/').to_owned(), ..self }
    }

    /// The checkout `files`, read from its folder `folder` (a monorepo's app), with the folders above as parents.
    pub fn in_folder(files: &[(&str, &str)], folder: &str) -> Self {
        Self::new(files).from_folder(folder)
    }

    /// `path` as a path in the checkout.
    fn at(&self, path: &str) -> String {
        if self.folder.is_empty() { path.to_owned() } else { format!("{}/{path}", self.folder) }
    }
}

impl RepoFiles for MemoryFiles {
    fn read(&self, path: &str) -> Option<Vec<u8>> {
        if self.leads_out(path) {
            self.unread.get_or_init(|| ConfigError::leads_out(path));
            return None;
        }
        let bytes = self.files.get(&self.at(path))?;
        if u64::try_from(bytes.len()).unwrap_or(u64::MAX) > LARGEST_REPO_FILE {
            self.unread.get_or_init(|| ConfigError::too_large(path));
            return None;
        }
        Some(bytes.clone())
    }

    fn unread(&self) -> Option<ConfigError> {
        self.unread.get().cloned()
    }

    fn leads_out(&self, path: &str) -> bool {
        self.leading_out.contains(self.at(path).trim_end_matches('/'))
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
        Some(Box::new(Self { folder: above, ..self.clone() }))
    }
}

#[cfg(test)]
mod tests {
    use weft_testkit::repo_files::Holds;

    use super::*;

    weft_testkit::repo_files_contract!(|holds, folder| {
        let bytes = |held: &Holds| match held {
            Holds::Text(text) => Some(text.as_bytes().to_vec()),
            Holds::Bytes(size) => Some(vec![0; usize::try_from(*size).unwrap()]),
            Holds::LinkOut => None,
        };
        let files: Vec<(&str, Vec<u8>)> =
            holds.iter().filter_map(|(path, held)| Some((*path, bytes(held)?))).collect();
        let files: Vec<(&str, &[u8])> = files.iter().map(|(path, bytes)| (*path, bytes.as_slice())).collect();
        let links = holds.iter().filter(|(_, held)| matches!(held, Holds::LinkOut)).map(|(path, _)| *path);
        let links: Vec<&str> = links.collect();
        (MemoryFiles::from_bytes(&files).with_links_out(&links).from_folder(folder), ())
    });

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
