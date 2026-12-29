//! The keys sshd finds for an account, in the files it would read.

use weft_domain::HostFile;
use weft_domain::ssh::keys_only::{Account, SshdSettings};

use super::SshKeysOnly;
use crate::host_files;

impl SshKeysOnly {
    /// One text of all of the account's files: sshd goes by the first line in them that names a key.
    pub(super) fn keys_of(&self, account: &Account, sshd: &SshdSettings) -> String {
        let group = self.run("getent", &["group", &account.name]).unwrap_or_default();
        let text_of = |file: String| match host_files::file(&self.at(&file)) {
            HostFile::Said(text) if !sshd.strict || self.is_kept(account, &group, &file) => Some(text),
            _ => None,
        };
        sshd.key_files(account).into_iter().filter_map(text_of).collect::<Vec<_>>().join("\n")
    }

    /// Whether nobody else may change `file`, or a folder it is in up to the account's home: sshd passes over it
    /// otherwise, and says so in its log alone. It looks at where a link leads, not at the link.
    fn is_kept(&self, account: &Account, group: &str, file: &str) -> bool {
        let real = |file: &str| host_files::real(&self.at(file));
        let (Some(file), Some(root)) = (real(file), real("/")) else { return false };
        let top = real(&account.home).filter(|home| file.starts_with(home)).unwrap_or(root);
        file.ancestors()
            .take_while(|at| at.starts_with(&top))
            .all(|at| host_files::kept(at).is_some_and(|kept| account.alone_changes(kept, group)))
    }
}
