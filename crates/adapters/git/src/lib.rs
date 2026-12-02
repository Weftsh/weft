//! Fetches code with the `git` command line: only the one commit a build needs, never the history.

use std::path::Path;
use std::process::Command;

use weft_domain::RepoRef;
use weft_ports::{Source, SourceError};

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

impl Source for GitSource {
    fn fetch(
        &self,
        repo: &RepoRef,
        branch: &str,
        commit: Option<&str>,
        into: &Path,
    ) -> Result<String, SourceError> {
        let url = format!("{}/{}/{}.git", self.base, repo.owner(), repo.name());
        // `--` before the repository and the commit: whatever they say, git never reads them as options.
        let into_text = into.to_string_lossy().into_owned();
        match commit {
            None => git(&[
                "clone",
                "--quiet",
                "--depth",
                "1",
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
                git(&["-C", &into_text, "fetch", "--quiet", "--depth", "1", "--", &url, sha])?;
                git(&["-C", &into_text, "checkout", "--quiet", "FETCH_HEAD"])
            }
        }
        .map_err(|error| match error {
            SourceError::NotFound(_) => {
                SourceError::NotFound(format!("{repo} at {}", commit.unwrap_or(branch)))
            }
            other => other,
        })?;
        let head = git_output(&["-C", &into_text, "rev-parse", "HEAD"])?;
        Ok(head.trim().to_owned())
    }
}

fn git(args: &[&str]) -> Result<(), SourceError> {
    git_output(args).map(|_| ())
}

/// Runs git, and returns what it printed.
fn git_output(args: &[&str]) -> Result<String, SourceError> {
    // Never wait for a password prompt: a private repository without credentials fails at once.
    let output = Command::new("git")
        .args(args)
        .env("GIT_TERMINAL_PROMPT", "0")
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
mod tests {
    use weft_testkit::TempDir;

    use super::*;

    /// A bare repository at `<dir>/acme/shop.git` with one commit on `main`; returns that commit.
    fn upstream(dir: &Path) -> String {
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
        assert_eq!(source(&dir).fetch(&shop(), "main", None, &into).unwrap(), sha);
        assert!(into.join("vercel.json").is_file());
    }

    #[test]
    fn fetches_exactly_one_commit() {
        let dir = TempDir::new("git-commit");
        let sha = upstream(dir.path());
        let into = dir.path().join("checkout");
        assert_eq!(source(&dir).fetch(&shop(), "main", Some(&sha), &into).unwrap(), sha);
        assert!(into.join("vercel.json").is_file());
    }

    #[test]
    fn says_when_the_branch_or_repository_is_not_there() {
        let dir = TempDir::new("git-missing");
        upstream(dir.path());
        let missing_branch = source(&dir).fetch(&shop(), "nope", None, &dir.path().join("a"));
        assert!(matches!(missing_branch, Err(SourceError::NotFound(_))), "{missing_branch:?}");
        let other = RepoRef::parse("acme/other").unwrap();
        let missing_repo = source(&dir).fetch(&other, "main", None, &dir.path().join("b"));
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
        let by_commit = source(&dir).fetch(&shop(), "main", Some(&attack), &dir.path().join("a"));
        let by_branch = source(&dir).fetch(&shop(), &attack, None, &dir.path().join("b"));
        assert!(!marker.exists(), "git ran the injected command");
        assert!(by_commit.is_err() && by_branch.is_err(), "{by_commit:?} {by_branch:?}");
    }
}
