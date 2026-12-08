//! Fetches code with the `git` command line: only the one commit a build needs, never the history. A private
//! repository is read with the token GitHub gave for it (decision 0045), handed to git in its environment as an
//! `Authorization` header for the repository's host alone: never on a command line, where any process could
//! read it, and never in `.git/config`, which the build can.

use std::path::Path;
use std::process::Command;

use base64::Engine;
use base64::engine::general_purpose::STANDARD;
use weft_domain::{CommitNote, RepoRef, RepoToken};
use weft_ports::{Fetched, Source, SourceError};

/// Clones `<base>/<owner>/<name>.git`. `base` is `https://github.com` in production.
#[derive(Debug, Clone)]
pub struct GitSource {
    base: String,
}

impl GitSource {
    pub fn new(base: impl Into<String>) -> Self {
        Self { base: base.into().trim_end_matches('/').to_owned() }
    }

    pub fn github() -> Self {
        Self::new("https://github.com")
    }
}

/// The commits a build's checkout holds, as Vercel's does: enough for an `ignoreCommand` that compares `HEAD^`
/// with `HEAD` (decision 0068), not a repository's whole history.
const DEPTH: &str = "10";

impl Source for GitSource {
    fn fetch(
        &self,
        repo: &RepoRef,
        branch: &str,
        commit: Option<&str>,
        token: Option<&RepoToken>,
        into: &Path,
    ) -> Result<Fetched, SourceError> {
        let url = format!("{}/{}/{}.git", self.base, repo.owner(), repo.name());
        let env = token.map(|t| self.with_token(t)).unwrap_or_default();
        let git = |args: &[&str]| git_output(args, &env).map(|_| ());
        // `--` before the repository and the commit: whatever they say, git never reads them as options.
        let into_text = into.to_string_lossy().into_owned();
        match commit {
            None => git(&[
                "clone",
                "--quiet",
                "--depth",
                DEPTH,
                "--single-branch",
                "--branch",
                branch,
                "--",
                &url,
                &into_text,
            ]),
            Some(sha) => {
                std::fs::create_dir_all(into).map_err(|e| SourceError::Failed(e.to_string()))?;
                git(&["-C", &into_text, "init", "--quiet"])?;
                git(&["-C", &into_text, "fetch", "--quiet", "--depth", DEPTH, "--", &url, sha])?;
                git(&["-C", &into_text, "checkout", "--quiet", "FETCH_HEAD"])
            }
        }
        .map_err(|error| match error {
            SourceError::NotFound(_) => {
                SourceError::NotFound(format!("{repo} at {}", commit.unwrap_or(branch)))
            }
            other => other,
        })?;
        let head = git_output(&["-C", &into_text, "rev-parse", "HEAD"], &[])?;
        Ok(Fetched { commit: head.trim().to_owned(), note: note(&into_text) })
    }
}

/// What the commit checked out in `into` says of itself (decision 0141), read before anything runs there: its whole
/// message and its author's name as the commit holds them, never as the repository's `.mailmap` would rename them,
/// as GitHub gives them. None where git will not say.
fn note(into: &str) -> Option<CommitNote> {
    let read = |format: &str| git_output(&["-C", into, "log", "-1", "--no-mailmap", format], &[]).ok();
    Some(CommitNote::new(&read("--format=%B")?, &read("--format=%an")?))
}

impl GitSource {
    /// Git's settings, as environment variables, that send `token` to this source's host and nowhere else: the
    /// header is scoped to the host's URL, and redirects, which could lead elsewhere, are not followed.
    fn with_token(&self, token: &RepoToken) -> Vec<(String, String)> {
        let basic = STANDARD.encode(format!("x-access-token:{}", token.reveal()));
        [
            ("GIT_CONFIG_COUNT", "2".to_owned()),
            ("GIT_CONFIG_KEY_0", format!("http.{}/.extraheader", self.base)),
            ("GIT_CONFIG_VALUE_0", format!("Authorization: Basic {basic}")),
            ("GIT_CONFIG_KEY_1", "http.followRedirects".to_owned()),
            ("GIT_CONFIG_VALUE_1", "false".to_owned()),
        ]
        .into_iter()
        .map(|(k, v)| (k.to_owned(), v))
        .collect()
    }
}

/// Runs git with `env` added to its environment, and returns what it printed.
fn git_output(args: &[&str], env: &[(String, String)]) -> Result<String, SourceError> {
    // Never wait for a password prompt: a private repository without credentials fails at once.
    let output = Command::new("git")
        .args(args)
        .env("GIT_TERMINAL_PROMPT", "0")
        .envs(env.iter().map(|(k, v)| (k.as_str(), v.as_str())))
        .output()
        .map_err(|e| SourceError::Failed(format!("git could not start: {e}")))?;
    if output.status.success() {
        return Ok(String::from_utf8_lossy(&output.stdout).into_owned());
    }
    let stderr = String::from_utf8_lossy(&output.stderr).trim().to_owned();
    let missing = [
        "not found",
        "Could not find remote branch",
        "does not appear to be a git repository",
        "not our ref",
    ];
    if missing.iter().any(|m| stderr.contains(m)) {
        Err(SourceError::NotFound(stderr))
    } else {
        Err(SourceError::Failed(stderr))
    }
}

#[cfg(test)]
#[path = "http_tests.rs"]
mod http_tests;

#[cfg(test)]
mod tests {
    use weft_testkit::TempDir;

    use super::*;

    /// A bare repository at `<dir>/acme/shop.git` with one commit on `main`; returns that commit.
    pub(super) fn upstream(dir: &Path) -> String {
        let work = dir.join("work");
        std::fs::create_dir_all(&work).unwrap();
        let run = |args: &[&str], at: &Path| {
            let ok = Command::new("git").args(args).current_dir(at).output().unwrap();
            assert!(ok.status.success(), "git {args:?}: {}", String::from_utf8_lossy(&ok.stderr));
            String::from_utf8_lossy(&ok.stdout).trim().to_owned()
        };
        run(&["init", "--quiet", "--initial-branch", "main"], &work);
        std::fs::write(work.join("vercel.json"), "{}").unwrap();
        run(&["add", "."], &work);
        run(
            &["-c", "user.name=t", "-c", "user.email=t@example.com", "commit", "--quiet", "-m", "first"],
            &work,
        );
        let sha = run(&["rev-parse", "HEAD"], &work);
        std::fs::create_dir_all(dir.join("acme")).unwrap();
        run(&["clone", "--quiet", "--bare", "work", "acme/shop.git"], dir);
        run(&["config", "uploadpack.allowReachableSHA1InWant", "true"], &dir.join("acme/shop.git"));
        sha
    }

    fn source(dir: &TempDir) -> GitSource {
        GitSource::new(format!("file://{}", dir.path().display()))
    }

    fn shop() -> RepoRef {
        RepoRef::parse("acme/shop").unwrap()
    }

    #[test]
    fn clones_the_tip_of_a_branch_and_says_which_commit_it_was() {
        let dir = TempDir::new("git-branch");
        let sha = upstream(dir.path());
        let into = dir.path().join("checkout");
        assert_eq!(source(&dir).fetch(&shop(), "main", None, None, &into).unwrap().commit, sha);
        assert!(into.join("vercel.json").is_file());
    }

    #[test]
    fn fetches_exactly_one_commit() {
        let dir = TempDir::new("git-commit");
        let sha = upstream(dir.path());
        let into = dir.path().join("checkout");
        assert_eq!(source(&dir).fetch(&shop(), "main", Some(&sha), None, &into).unwrap().commit, sha);
        assert!(into.join("vercel.json").is_file());
    }

    #[test]
    fn holds_the_commits_before_it_so_an_ignore_command_can_compare_them() {
        let dir = TempDir::new("git-depth");
        let first = upstream(dir.path());
        let git = |args: &[&str]| {
            let out = Command::new("git").args(args).current_dir(dir.path().join("work")).output().unwrap();
            assert!(out.status.success(), "git {args:?}: {}", String::from_utf8_lossy(&out.stderr));
            String::from_utf8_lossy(&out.stdout).trim().to_owned()
        };
        std::fs::write(dir.path().join("work/index.html"), "<h1>second</h1>").unwrap();
        git(&["add", "."]);
        git(&["-c", "user.name=t", "-c", "user.email=t@example.com", "commit", "--quiet", "-m", "second"]);
        let second = git(&["rev-parse", "HEAD"]);
        git(&["push", "--quiet", "../acme/shop.git", "main"]);
        // Over file://, as from a host: a plain path would ignore the depth.
        for (name, commit) in [("by-branch", None), ("by-commit", Some(second.as_str()))] {
            let into = dir.path().join(name);
            assert_eq!(source(&dir).fetch(&shop(), "main", commit, None, &into).unwrap().commit, second);
            let parent =
                Command::new("git").args(["rev-parse", "HEAD^"]).current_dir(&into).output().unwrap();
            assert_eq!(String::from_utf8_lossy(&parent.stdout).trim(), first, "{name}");
        }
    }

    #[test]
    fn says_what_the_commit_says_of_itself_as_its_author_wrote_it() {
        let dir = TempDir::new("git-note");
        upstream(dir.path());
        let git = |args: &[&str]| {
            let out = Command::new("git").args(args).current_dir(dir.path().join("work")).output().unwrap();
            assert!(out.status.success(), "git {args:?}: {}", String::from_utf8_lossy(&out.stderr));
        };
        // A .mailmap would rename the author for anyone who asked git to use it: the note never does.
        std::fs::write(dir.path().join("work/.mailmap"), "Someone Else <ada@example.com>\n").unwrap();
        git(&["add", "."]);
        let message = "Fix the cart [skip deploy]\n\nIt dropped the last item.\n";
        git(&[
            "-c",
            "user.name=Ada Lovelace",
            "-c",
            "user.email=ada@example.com",
            "commit",
            "--quiet",
            "-m",
            message,
        ]);
        git(&["push", "--quiet", "../acme/shop.git", "main"]);
        let fetched = source(&dir).fetch(&shop(), "main", None, None, &dir.path().join("checkout")).unwrap();
        let note = fetched.note.unwrap();
        assert_eq!(note.message(), "Fix the cart [skip deploy]\n\nIt dropped the last item.");
        assert_eq!(note.author(), "Ada Lovelace");
    }

    #[test]
    fn says_when_the_branch_or_repository_is_not_there() {
        let dir = TempDir::new("git-missing");
        upstream(dir.path());
        let missing_branch = source(&dir).fetch(&shop(), "nope", None, None, &dir.path().join("a"));
        assert!(matches!(missing_branch, Err(SourceError::NotFound(_))), "{missing_branch:?}");
        let other = RepoRef::parse("acme/other").unwrap();
        let missing_repo = source(&dir).fetch(&other, "main", None, None, &dir.path().join("b"));
        assert!(
            matches!(missing_repo, Err(SourceError::NotFound(ref m)) if m == "acme/other at main"),
            "{missing_repo:?}"
        );
    }

    #[test]
    fn never_reads_a_commit_or_branch_as_an_option() {
        let dir = TempDir::new("git-inject");
        upstream(dir.path());
        let marker = dir.path().join("pwned");
        let attack = format!("--upload-pack=touch {}", marker.display());
        let by_commit = source(&dir).fetch(&shop(), "main", Some(&attack), None, &dir.path().join("a"));
        let by_branch = source(&dir).fetch(&shop(), &attack, None, None, &dir.path().join("b"));
        assert!(!marker.exists(), "git ran the injected command");
        assert!(by_commit.is_err() && by_branch.is_err(), "{by_commit:?} {by_branch:?}");
    }
}
