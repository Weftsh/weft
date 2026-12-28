//! Fetches code with the `git` command line: only the one commit a build needs, never the history. A private
//! repository is read with the token GitHub gave for it (decision 0045), handed to git in its environment as an
//! `Authorization` header for the repository's host alone: never on a command line, where any process could
//! read it, and never in `.git/config`, which the build can.

use std::io::ErrorKind;
use std::path::Path;
use std::process::{Command, Output};
use std::time::Duration;

use base64::Engine;
use base64::engine::general_purpose::STANDARD;
use weft_domain::{CommitNote, RepoRef, RepoToken};
use weft_os::output_at_most;
use weft_ports::{Fetched, Source, SourceError, text_at_most};

/// How long one git command may take, the clone of a large repository over a slow link included. The agent does one job
/// at a time, so a fetch from a server that stopped answering would hold every deploy after it.
const WITHIN: Duration = Duration::from_secs(20 * 60);

/// How long a transfer over HTTPS may go with nothing received before git gives up on it by itself, sooner than `WITHIN`.
/// A host still putting a large repository together is not silent: it sends git's keepalive meanwhile.
const SILENCE: Duration = Duration::from_secs(5 * 60);

/// The most kept of what git prints: a commit's message is as long as whoever wrote it liked.
const MOST_PRINTED: u64 = 1024 * 1024;

/// The fewest characters at the end of a line git said that are taken for the beginning of a token: fewer give nothing of
/// it away, and end many a word.
const SHORTEST_BEGUN: usize = 5;

/// Clones `<base>/<owner>/<name>.git`. `base` is `https://github.com` in production.
#[derive(Debug, Clone)]
pub struct GitSource {
    base: String,
    /// How long each git command may take: `WITHIN`, or less in a test.
    within: Duration,
    /// How long a transfer may go with nothing received: `SILENCE`, or less in a test. Git counts it in whole seconds,
    /// and takes none for no limit.
    silence: Duration,
}

impl GitSource {
    pub fn new(base: impl Into<String>) -> Self {
        Self { base: base.into().trim_end_matches('/').to_owned(), within: WITHIN, silence: SILENCE }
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
        let git = |args: &[&str]| self.git(args, &env).map(|_| ());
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
            SourceError::Failed(why) => SourceError::Failed(match token {
                Some(token) => without(token, &why),
                None => why,
            }),
        })?;
        let head = self.git(&["-C", &into_text, "rev-parse", "HEAD"], &[])?;
        Ok(Fetched { commit: head.trim().to_owned(), note: self.note(&into_text) })
    }
}

impl GitSource {
    /// What the commit checked out in `into` says of itself (decision 0141), read before anything runs there: its
    /// whole message and its author's name as the commit holds them, never as the repository's `.mailmap` would rename
    /// them, as GitHub gives them. None where git will not say.
    fn note(&self, into: &str) -> Option<CommitNote> {
        let read = |format: &str| self.git(&["-C", into, "log", "-1", "--no-mailmap", format], &[]).ok();
        Some(CommitNote::new(&read("--format=%B")?, &read("--format=%an")?))
    }

    /// Git's settings, as environment variables, that send `token` to this source's host and nowhere else: the
    /// header is scoped to the host's URL, and redirects, which could lead elsewhere, are not followed.
    fn with_token(&self, token: &RepoToken) -> Vec<(String, String)> {
        let basic = basic(token);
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

    /// Runs git with `env` added to its environment, and returns what it printed. A host that takes the connection and
    /// then says nothing, or sends without end, holds a build no longer than `within`: git is stopped then, with what
    /// it started.
    fn git(&self, args: &[&str], env: &[(String, String)]) -> Result<String, SourceError> {
        let mut git = Command::new("git");
        // The variables that name a repository, as a hook's caller has them, come before the folder git is told of. They
        // go before `env` comes: the count of the settings that hold the token is one of them.
        for name in self.ran(Command::new("git").args(["rev-parse", "--local-env-vars"]))?.lines() {
            git.env_remove(name);
        }
        git.args(args)
            // Never wait for a password prompt: a private repository without credentials fails at once.
            .env("GIT_TERMINAL_PROMPT", "0")
            // Nor on a transfer that has stopped: nothing for `silence`. A host still putting a large repository
            // together sends git's keepalive meanwhile, five bytes every five seconds, and is waited for: the limit is
            // the one byte a second that comes to, and no more.
            .env("GIT_HTTP_LOW_SPEED_LIMIT", "1")
            .env("GIT_HTTP_LOW_SPEED_TIME", self.silence.as_secs().to_string())
            .envs(env.iter().map(|(k, v)| (k, v)));
        self.ran(&mut git)
    }

    /// What `git` printed, or why it failed: it is stopped after `within`.
    fn ran(&self, git: &mut Command) -> Result<String, SourceError> {
        let output = output_at_most(git, self.within, MOST_PRINTED).map_err(|e| match e.kind() {
            ErrorKind::TimedOut => SourceError::Failed(e.to_string()),
            _ => SourceError::Failed(format!("git could not start: {e}")),
        })?;
        said(&output)
    }
}

/// `token` as git sends it.
fn basic(token: &RepoToken) -> String {
    STANDARD.encode(format!("x-access-token:{}", token.reveal()))
}

/// What git `said` without `token`, in either form: git says on what its host tells it, and a host can say back what it
/// was sent. Git can be stopped in the middle of saying it, so a beginning of it at the end of a line goes too, also
/// before the spaces git puts after each line of its host's.
fn without(token: &RepoToken, said: &str) -> String {
    let mut said = said.to_owned();
    for secret in [basic(token).as_str(), token.reveal()].into_iter().filter(|secret| !secret.is_empty()) {
        let line = |line: &str| {
            let line = line.replace(secret, "[redacted]");
            let text = line.trim_end();
            let after = line.strip_prefix(text).unwrap_or_default();
            let mut begun = (SHORTEST_BEGUN..secret.len()).rev().filter_map(|length| secret.get(..length));
            let kept = begun.find_map(|begun| text.strip_suffix(begun));
            kept.map(|kept| format!("{kept}[redacted]{after}")).unwrap_or(line)
        };
        said = said.split_inclusive(['\n', '\r']).map(line).collect();
    }
    said
}

/// What git printed, or why it failed.
fn said(output: &Output) -> Result<String, SourceError> {
    let read = |printed: &[u8]| text_at_most(printed, MOST_PRINTED);
    if output.status.success() {
        return read(&output.stdout)
            .map_err(|e| SourceError::Failed(format!("what git printed could not be read: {e}")));
    }
    let stderr = read(&output.stderr).unwrap_or_default().trim().to_owned();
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
    use weft_testkit::{TempDir, told_when_stopped};

    use super::*;

    /// A bare repository at `<dir>/acme/shop.git` with one commit on `main`; returns that commit.
    pub(super) fn upstream(dir: &Path) -> String {
        let work = dir.join("work");
        std::fs::create_dir_all(&work).unwrap();
        let run = |args: &[&str], at: &Path| {
            let ok = weft_testkit::git(at).args(args).output().unwrap();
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
    fn leaves_alone_the_repository_its_callers_variables_name() {
        let name = "tests::leaves_alone_the_repository_its_callers_variables_name";
        weft_testkit::spares_the_callers_repository(name, |folder| {
            std::fs::write(folder.join("theirs"), "theirs").unwrap();
            let source = GitSource::new("https://example.com".to_owned());
            let at = ["-C", folder.to_str().unwrap(), "-c", "user.name=t", "-c", "user.email=t@example.com"];
            for args in [&["init", "--quiet"][..], &["add", "."], &["commit", "--quiet", "-m", "theirs"]] {
                source.git(&[&at[..], &["-c", "commit.gpgsign=false"], args].concat(), &[]).unwrap();
            }
        });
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
            let out = weft_testkit::git(&dir.path().join("work")).args(args).output().unwrap();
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
            let parent = weft_testkit::git(&into).args(["rev-parse", "HEAD^"]).output().unwrap();
            assert_eq!(String::from_utf8_lossy(&parent.stdout).trim(), first, "{name}");
        }
    }

    #[test]
    fn says_what_the_commit_says_of_itself_as_its_author_wrote_it() {
        let dir = TempDir::new("git-note");
        upstream(dir.path());
        let git = |args: &[&str]| {
            let out = weft_testkit::git(&dir.path().join("work")).args(args).output().unwrap();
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

    /// The agent does one job at a time: a git that waited for good held every deploy after this one.
    #[test]
    fn stops_a_fetch_from_a_server_that_never_answers() {
        // It takes each connection, and says nothing on it.
        let silent = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
        let dir = TempDir::new("git-silent");
        silent.set_nonblocking(true).unwrap();
        let base = format!("http://{}", silent.local_addr().unwrap());
        let commit = "a".repeat(40);
        for (name, commit) in [("by-branch", None), ("by-commit", Some(commit.as_str()))] {
            told_when_stopped(
                |within| {
                    let source = GitSource { within, ..GitSource::new(&base) };
                    let into = dir.path().join(format!("{name}-{within:?}"));
                    let fetched = source.fetch(&shop(), "main", commit, None, &into);
                    let Err(SourceError::Failed(why)) = fetched else { panic!("{name}: {fetched:?}") };
                    // A git stopped before it came to its host says nothing of one that never answers.
                    let asked = std::iter::from_fn(|| silent.accept().ok()).count() > 0;
                    (asked, why)
                },
                |limit| (true, format!("git had not ended after {limit}, and was stopped")),
            );
        }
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
