//! A repository made up for a test of the changelog's notes: `main` with a release out, and pull requests merged into it
//! as GitHub does.

use crate::test_programs::program;
use std::path::{Path, PathBuf};
use std::process::Command;

pub(crate) struct Repo {
    pub(crate) dir: PathBuf,
}

impl Drop for Repo {
    fn drop(&mut self) {
        drop(std::fs::remove_dir_all(&self.dir));
    }
}

/// The changelog the made-up `main` starts with.
pub(crate) const CHANGELOG: &str =
    "# Changelog\n\n## Unreleased\n\n- Waiting.\n\n## 0.1.0 (2026-12-20)\n\n- First.\n";

impl Repo {
    /// `main` with 0.1.0 released, and the repository's own scripts.
    pub(crate) fn new(name: &str) -> Self {
        let dir = std::env::temp_dir().join(format!("xtask-notes-{}-{name}", std::process::id()));
        drop(std::fs::remove_dir_all(&dir));
        std::fs::create_dir_all(&dir).unwrap();
        let repo = Self { dir };
        repo.git(&["init", "-q", "-b", "main"]);
        let scripts = [
            "tools/lib/changelog.sh",
            "tools/lib/release-before.sh",
            "tools/lib/release-commit.sh",
            "tools/lib/release-walk.sh",
            "tools/release-notes.sh",
            "tools/walk/walked.sh",
        ];
        for script in scripts {
            let own = Path::new(env!("CARGO_MANIFEST_DIR")).join("..").join(script);
            repo.write(script, &std::fs::read_to_string(own).unwrap());
        }
        repo.write("CHANGELOG.md", CHANGELOG);
        repo.commit("Start");
        repo.git(&["tag", "v0.1.0"]);
        repo
    }

    pub(crate) fn git(&self, args: &[&str]) -> String {
        let me = ["-c", "user.name=t", "-c", "user.email=t@example.com", "-c", "commit.gpgsign=false"];
        let ran = Command::new("git")
            .args(me)
            .args(["-c", "core.hooksPath=/dev/null", "-c", "protocol.file.allow=always"])
            .args(args)
            .current_dir(&self.dir)
            .output()
            .unwrap();
        assert!(ran.status.success(), "git {args:?}: {}", String::from_utf8_lossy(&ran.stderr));
        String::from_utf8(ran.stdout).unwrap().trim_end().to_owned()
    }

    pub(crate) fn write(&self, file: &str, text: &str) {
        let path = self.dir.join(file);
        std::fs::create_dir_all(path.parent().unwrap()).unwrap();
        std::fs::write(path, text).unwrap();
    }

    /// A commit of all there is, also of nothing.
    pub(crate) fn commit(&self, message: &str) {
        self.git(&["add", "-A"]);
        self.git(&["commit", "-q", "--allow-empty", "-m", message]);
    }

    /// A new branch from `from`, with a scenario of its own changed and a commit for each of `messages`.
    pub(crate) fn branch(&self, name: &str, from: &str, messages: &[&str]) {
        self.git(&["checkout", "-q", "-b", name, from]);
        self.write(&format!("specs/features/{name}.feature"), name);
        for message in messages {
            self.commit(message);
        }
    }

    /// Merges the branch `name` into the one `into`, as GitHub merges the pull request `number`.
    pub(crate) fn merge(&self, into: &str, number: u32, name: &str) {
        self.git(&["checkout", "-q", into]);
        let message = format!("Merge pull request #{number} from Weftsh/{name}\n\nTitle of {name}");
        self.git(&["merge", "-q", "--no-ff", "-m", &message, name]);
    }

    /// What `tools/lib/changelog.sh` answers, on both its outputs, and its exit code.
    pub(crate) fn script(&self, args: &[&str]) -> (String, Option<i32>) {
        let mut script = program("sh");
        let ran = script.arg("tools/lib/changelog.sh").args(args).current_dir(&self.dir).output().unwrap();
        let text = [ran.stdout, ran.stderr].concat();
        (String::from_utf8(text).unwrap(), ran.status.code())
    }

    /// A clone of the branch `name`, `depth` commits deep.
    pub(crate) fn shallow(&self, name: &str, depth: &str) -> Self {
        let dir = self.dir.with_extension("shallow");
        drop(std::fs::remove_dir_all(&dir));
        let from = format!("file://{}", self.dir.display());
        self.git(&[
            "clone",
            "-q",
            "--depth",
            depth,
            "--no-single-branch",
            "-b",
            name,
            &from,
            dir.to_str().unwrap(),
        ]);
        Self { dir }
    }
}
