//! A server somebody connected, as `weft-ssh-keys-only` meets it (decision 2034): its files in a folder, and stand-ins for
//! the programs it asks. `sshd` reads the folder's own settings, as sshd does: drop-ins first where the main file
//! includes them, and the first value of each setting. A real sshd reads the setting itself in
//! `crates/adapters/runc/src/lockdown_tests.rs`.

use std::os::unix::fs::{MetadataExt, PermissionsExt};
use std::path::{Path, PathBuf};
use std::time::{Duration, SystemTime};

use weft_domain::Timestamp;

use crate::{TempDir, write_program};

/// The owner's key and its fingerprint, as `ssh-keygen -l` prints it.
pub const OWNERS_KEY: &str =
    "ssh-ed25519 AAAAC3NzaC1lZDI1NTE5AAAAID+czt0v6Y/wT4Q64yeVPbFndQGIMfBQ6KLkPn9chnCf";
pub const OWNERS_PRINT: &str = "SHA256:UycJGfCj2qOwwwZ6sxZPKiiIqcAHdLdXZeVjcdc0rjY";
/// The key Weft made for the server, and its fingerprint.
pub const WEFTS_KEY: &str =
    "ssh-ed25519 AAAAC3NzaC1lZDI1NTE5AAAAIBkmWCbxTBctC25HTTwh9uh6iQqH6ZnQ2YhXjmVtjQ48 weft@srv_1";
pub const WEFTS_PRINT: &str = "SHA256:NZ4L6xpcfw/wDeN7g/svCEHZbnKBJe8t904i/MPGxe0";

const SSHD: &str = r#"case $1 in
  -t) if [ -e "$at/refuses" ]; then cat "$at/refuses" >&2; exit 255; fi ;;
  -T)
    { if grep -qi '^include' "$at/etc/ssh/sshd_config"; then cat "$at"/etc/ssh/sshd_config.d/*.conf; fi
      cat "$at/etc/ssh/sshd_config"
      printf '%s\n' '#unset ' 'permitrootlogin prohibit-password' 'pubkeyauthentication yes' 'passwordauthentication yes' \
        'kbdinteractiveauthentication yes' 'authenticationmethods any' \
        'authorizedkeysfile .ssh/authorized_keys .ssh/authorized_keys2'
    } 2>/dev/null | awk 'tolower($1) == "match" { matched = 1 } /^#unset/ { matched = 0 }
      NF && !/^#/ && !matched { name = tolower($1); if (name != "include" && !seen[name]++) { $1 = name; print } }' ;;
esac"#;

/// Only root may become another user, so this reads as whoever runs the tests. What `shut` names is refused.
const SETPRIV: &str = r#"shift 3
if grep -qxF "$2" "$at/shut" 2>/dev/null; then echo "cat: $2: Permission denied" >&2; exit 1; fi
exec "$@""#;

const DAY: Duration = Duration::from_secs(24 * 60 * 60);

#[derive(Debug)]
pub struct SshServer {
    dir: TempDir,
    now: Timestamp,
}

impl SshServer {
    /// One that takes passwords, whose user `deploy` may use sudo and `guest` may not. Nobody has signed in.
    #[must_use]
    pub fn connected() -> Self {
        // When a file was changed cannot be set, so the clock is: a sign-in of some hours ago is after all that is written
        // here, and one of more than a day ago before it.
        let here = SystemTime::now().duration_since(SystemTime::UNIX_EPOCH).unwrap() + DAY;
        let now = Timestamp::from_millis(u64::try_from(here.as_millis()).unwrap());
        let server = Self { dir: TempDir::new("ssh-server"), now };
        server.write(
            "etc/ssh/sshd_config",
            "Include /etc/ssh/sshd_config.d/*.conf\nPasswordAuthentication yes\n",
        );
        std::fs::create_dir_all(server.at("etc/ssh/sshd_config.d")).unwrap();
        server.write("journal", "");
        let id = std::fs::metadata(server.root()).unwrap().uid();
        server.write(
            "etc/passwd",
            // Its files belong to whoever runs the tests, and so are root's and deploy's here.
            &format!(
                "root:x:{id}:0:root:/root:/bin/bash\ndeploy:x:{id}:1000::/home/deploy:/bin/bash\n\
                 guest:x:1001:1001::/home/guest:/bin/bash\n"
            ),
        );
        server.write("etc/group", "sudo:x:27:ops,deploy\n");
        server.program("sshd", SSHD);
        server.program("systemctl", "[ ! -e \"$at/reload-fails\" ] || exit 1");
        server.program("journalctl", "cat \"$at/journal\"");
        server.program("getent", "grep \"^$2:\" \"$at/etc/$1\"");
        server.program("setpriv", SETPRIV);
        server
    }

    /// What time it is there: a day after it was made.
    #[must_use]
    pub fn now(&self) -> Timestamp {
        self.now
    }

    #[must_use]
    pub fn root(&self) -> &Path {
        self.dir.path()
    }

    #[must_use]
    pub fn programs(&self) -> PathBuf {
        self.at("bin")
    }

    #[must_use]
    pub fn at(&self, file: &str) -> PathBuf {
        self.dir.path().join(file)
    }

    /// Written so that none but its owner may change it or its folders, whatever the umask here.
    pub fn write(&self, file: &str, text: &str) {
        let at = self.at(file);
        std::fs::create_dir_all(at.parent().unwrap()).unwrap();
        std::fs::write(at, text).unwrap();
        self.set_mode(file, 0o644);
        for folder in Path::new(file).ancestors().skip(1).filter(|folder| !folder.as_os_str().is_empty()) {
            self.set_mode(folder.to_str().unwrap(), 0o755);
        }
    }

    pub fn set_mode(&self, file: &str, mode: u32) {
        std::fs::set_permissions(self.at(file), std::fs::Permissions::from_mode(mode)).unwrap();
    }

    /// The account whose file this is cannot read it, or not enter a folder it is in. What a real one says to that is in
    /// `crates/adapters/runc/src/authorized_keys_tests.rs`.
    pub fn shut(&self, file: &str) {
        self.write("shut", &format!("{}\n", self.at(file).display()));
    }

    /// When `file`, or the link of that name, was last changed: its text, its owner or its mode.
    #[must_use]
    pub fn changed(&self, file: &str) -> Timestamp {
        let is = std::fs::symlink_metadata(self.at(file)).unwrap();
        Timestamp::from_millis(u64::try_from(is.ctime() * 1000 + is.ctime_nsec() / 1_000_000).unwrap())
    }

    /// The text of `file`, or `None` where there is none.
    #[must_use]
    pub fn read(&self, file: &str) -> Option<String> {
        std::fs::read_to_string(self.at(file)).ok()
    }

    /// A program that writes down what it was asked, and whether Weft's setting was there then.
    fn program(&self, name: &str, body: &str) {
        std::fs::create_dir_all(self.programs()).unwrap();
        self.set_mode("bin", 0o755);
        let at = self.dir.path().display();
        let called = format!(
            "with=without; [ ! -e \"$at/etc/ssh/sshd_config.d/00-weft-keys-only.conf\" ] || with=with\n\
             echo \"{name} $* ($with)\" >> \"$at/calls\""
        );
        let text = format!("#!/bin/sh\nat='{at}'\n{called}\n{body}\n");
        write_program(&self.programs().join(name), &text);
    }

    /// How sshd was tried and reloaded so far, each with whether Weft's setting was there.
    #[must_use]
    pub fn tried_and_reloaded(&self) -> Vec<String> {
        let calls = self.read("calls").unwrap_or_default();
        let kept = |line: &&str| line.starts_with("sshd -t ") || line.starts_with("systemctl ");
        calls.lines().filter(kept).map(ToOwned::to_owned).collect()
    }

    /// `user` signed in by the key with this fingerprint, `ago` before now.
    pub fn signed_in(&self, user: &str, print: &str, ago: Duration) {
        self.logged("sshd", "0", user, print, self.now.minus(ago));
    }

    /// A line in the journal that says so, by the program `comm` of the user `uid`.
    pub fn logged(&self, comm: &str, uid: &str, user: &str, print: &str, at: Timestamp) {
        let line = format!(
            "{{\"_COMM\":\"{comm}\",\"_UID\":\"{uid}\",\"__REALTIME_TIMESTAMP\":\"{}000\",\"MESSAGE\":\"Accepted publickey \
             for {user} from 203.0.113.7 port 46566 ssh2: ED25519 {print}\"}}\n",
            at.as_millis()
        );
        self.write("journal", &(self.read("journal").unwrap_or_default() + &line));
    }
}
