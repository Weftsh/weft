//! The keys sshd finds for an account, in the files it would read, and what changed since it last did.

use weft_domain::Timestamp;
use weft_domain::ssh::keys_only::{Account, SshdSettings};

use super::SshKeysOnly;
use crate::host_files;

/// The accounts, as sshd asks for them: who there is, with which shell, until when, and in which groups.
const ACCOUNTS: [&str; 3] = ["/etc/passwd", "/etc/shadow", "/etc/group"];

impl SshKeysOnly {
    /// One text of all of the account's files: sshd goes by the first line in them that names a key.
    pub(super) fn keys_of(&self, account: &Account, sshd: &SshdSettings) -> String {
        let group = self.run("getent", &["group", &account.name]).unwrap_or_default();
        let text_of = |file: String| {
            let (program, words) = account.reads(self.at(&file).to_str()?);
            let text = self.run(program, &words.each_ref().map(String::as_str)).ok()?;
            (!sshd.strict || self.is_kept(account, &group, &file)).then_some(text)
        };
        sshd.key_files(account).into_iter().filter_map(text_of).collect::<Vec<_>>().join("\n")
    }

    /// A file sshd goes by for the account that was changed after `at`: a sign-in then proves nothing about it now. Folders
    /// are not looked at, whose time each new file in them changes: what those can do, `keys_of` asks.
    pub(super) fn changed_since(
        &self,
        at: Timestamp,
        account: &Account,
        sshd: &SshdSettings,
    ) -> Option<String> {
        ACCOUNTS
            .map(ToOwned::to_owned)
            .into_iter()
            .chain(self.configs().into_iter().map(|(file, _)| file))
            .chain(sshd.key_files(account))
            .find(|file| host_files::changed(&self.at(file)).is_some_and(|changed| changed > at))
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
