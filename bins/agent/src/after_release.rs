//! Which apps stopped answering after this server took a release (decision 0069). Told to take one, and before it
//! changes anything, the agent asks each app it serves for `GET /` through the router beside it, and notes those that
//! answer in `<data>/releases/answered`, beside `trial`. The release started, it asks them again once a minute, for an
//! hour from its first answered call, and says in every call which have not answered for ten minutes (`answered` has
//! the rules).
//!
//! It asks as the uptime check does (decision 0055), so an app asleep is left so and no app is kept awake, and with the
//! server's own key, which passes sign-in, the firewall and the redirect to HTTPS and goes to the router beside it alone.

use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering};
use std::sync::{Mutex, MutexGuard, PoisonError};
use std::time::{Duration, Instant};

use weft_contracts::{AppsSilent, FROZEN_HEADER, LOCAL_KEY_FILE, LOCAL_KEY_HEADER, VERSION};
use weft_domain::UPTIME_USER_AGENT;

use crate::Agent;
use crate::answered::{Note, Saw, Served, served};
use crate::crons::own_key;
use crate::kept_file::read_if_there;

const NOTE: &str = "answered";
/// How long one app may take to answer.
const ANSWER_LIMIT: Duration = Duration::from_secs(5);
/// How many are asked at once.
const AT_ONCE: usize = 8;
/// How long a release is held up to ask them all.
const HELD_UP: Duration = Duration::from_secs(30);
/// How often they are asked after it.
const LOOK_EVERY_MS: u64 = 60_000;

/// The note on disk, changed by one thread at a time.
pub(crate) struct Answers {
    path: PathBuf,
    changing: Mutex<()>,
    /// When the apps were last asked, in milliseconds.
    looked: Mutex<Option<u64>>,
}

impl Answers {
    /// The note in `data_dir`, as the agent starts. One of another release goes: this server went back from it, or
    /// never came to run it. One that cannot be read may be of this one, and stays.
    pub(crate) fn at_start(data_dir: &Path) -> Self {
        let answers = Self { path: path(data_dir), changing: Mutex::default(), looked: Mutex::default() };
        match read(&answers.path) {
            Ok(Some(note)) if note.is_of(VERSION) => {}
            Ok(_) => answers.put(None),
            Err(error) => answers.unread(&error),
        }
        answers
    }

    fn turn(&self) -> MutexGuard<'_, ()> {
        self.changing.lock().unwrap_or_else(PoisonError::into_inner)
    }

    /// Puts `note` in place of the one there; gives the one that was there. One that cannot be read stays, and the
    /// error is given: whoever replaced nothing has nothing to put back.
    pub(crate) fn replace(&self, note: Option<&Note>) -> std::io::Result<Option<Note>> {
        let _turn = self.turn();
        let before = read(&self.path).inspect_err(|error| self.unread(error))?;
        self.put(note);
        Ok(before)
    }

    /// Removes the note there, if it can be read.
    pub(crate) fn forget(&self) {
        // Why it stays is in the log.
        let _ = self.replace(None);
    }

    fn unread(&self, error: &std::io::Error) {
        tracing::warn!(
            path = %self.path.display(),
            %error,
            "cannot read which apps answered before a release: the note stays as it is, and none is said to have \
             stopped answering"
        );
    }

    /// Writes `note`, or removes what is there: also where it cannot be written, so that no older one stands for it.
    fn put(&self, note: Option<&Note>) {
        let written = note.map(|note| write(&self.path, note));
        if let Some(Err(error)) = &written {
            tracing::error!(
                path = %self.path.display(),
                %error,
                "cannot note which apps answer, so none is said to have stopped answering after a release"
            );
        }
        if !matches!(written, Some(Ok(())))
            && let Err(error) = std::fs::remove_file(&self.path)
            && error.kind() != std::io::ErrorKind::NotFound
        {
            tracing::error!(path = %self.path.display(), %error, "cannot remove the note of which apps answered");
        }
    }

    /// A call was answered at `now`, by the release running.
    pub(crate) fn called_in(&self, now: u64) {
        self.change(|note| note.called_in(now));
    }

    /// Changes the note of the release running, if there is one.
    fn change(&self, change: impl FnOnce(&mut Note)) {
        let _turn = self.turn();
        // `due` says why one cannot be read.
        let Some(before) = read(&self.path).ok().flatten().filter(|note| note.is_of(VERSION)) else { return };
        let mut note = before.clone();
        change(&mut note);
        if note != before {
            self.put(Some(&note));
        }
    }

    /// The note of the release running, when its apps are to be asked at `now`. Gone once its hour is over.
    fn due(&self, now: u64) -> Option<Note> {
        let mut looked = self.looked.lock().unwrap_or_else(PoisonError::into_inner);
        let lately = looked.is_some_and(|at| now.abs_diff(at) < LOOK_EVERY_MS);
        let note = match read(&self.path) {
            Ok(note) => note.filter(|note| note.is_of(VERSION))?,
            Err(error) => {
                if !lately {
                    *looked = Some(now);
                    self.unread(&error);
                }
                return None;
            }
        };
        if note.is_over(now) {
            self.forget();
            return None;
        }
        if lately || !note.looks(now) {
            return None;
        }
        *looked = Some(now);
        Some(note)
    }
}

impl Agent {
    /// Asks each app served here, before `version` is taken, and notes those that answer; gives the note this one
    /// replaced, or why it replaced none. An app there was no time to ask is not noted.
    pub(crate) fn note_what_answers(&self, version: &str) -> std::io::Result<Option<Note>> {
        let until = Instant::now() + HELD_UP;
        let left = || until.checked_duration_since(Instant::now()).filter(|left| !left.is_zero());
        let apps = self.last_routes().map(|table| served(&table)).unwrap_or_default();
        let seen = self.ask(&apps, &|| left().map(|left| left.min(ANSWER_LIMIT)));
        let answer: Vec<Served> = seen
            .into_iter()
            .filter(|(_, saw, _)| *saw == Saw::Answers)
            .map(|(app, ..)| app.clone())
            .collect();
        tracing::info!(
            version,
            asked = apps.len(),
            answer = answer.len(),
            "asked the apps here before a release"
        );
        self.answers.replace(Some(&Note::before(version, self.apps.now().as_millis(), answer)))
    }

    /// Asks the noted apps again when a minute has passed since the last time, and notes what they said. Ends early
    /// once `stop` is set, so the agent never waits for it.
    pub(crate) fn look_at_answers(&self, stop: &AtomicBool) {
        let Some(asked) = self.answers.due(self.apps.now().as_millis()) else { return };
        let Some(table) = self.last_routes() else { return };
        let mut here = served(&table);
        // One the disk floor stopped stays stopped until it is deployed again (decision 0185).
        here.retain(|app| asked.names(app) && !self.apps.is_stopped(&app.project, &app.revision));
        let seen = self.ask(&here, &|| (!stop.load(Ordering::SeqCst)).then_some(ANSWER_LIMIT));
        self.answers.change(|note| {
            // A release was taken, or gone back from, meanwhile.
            if !note.is(&asked) {
                return;
            }
            note.keep(&here);
            for (app, saw, at) in seen {
                if note.saw(app, saw, at) {
                    let Served { project, revision, .. } = app;
                    tracing::warn!(
                        project,
                        revision,
                        version = VERSION,
                        "an app that answered before this release has not for ten minutes"
                    );
                }
            }
        });
    }

    /// What each of `apps` says, and when it was asked, several at a time: each for as long as `limit` gives as its
    /// turn comes, and none from when it gives nothing.
    fn ask<'a>(
        &self,
        apps: &'a [Served],
        limit: &(dyn Fn() -> Option<Duration> + Sync),
    ) -> Vec<(&'a Served, Saw, u64)> {
        // Without the key the router answers for itself, by asking to sign in: that says nothing of the app.
        let key = match own_key(&self.config.data_dir) {
            Ok(key) => key,
            Err(error) => {
                tracing::warn!(
                    path = LOCAL_KEY_FILE,
                    %error,
                    "cannot read or make the key of this server's own requests"
                );
                return Vec::new();
            }
        };
        let http: ureq::Agent = ureq::Agent::config_builder()
            .http_status_as_error(false)
            .max_redirects(0)
            .timeout_global(Some(ANSWER_LIMIT))
            // The router beside this agent keeps an idle connection for 30 seconds (`bins/router/src/waits.rs`).
            .max_idle_age(Duration::from_secs(15))
            .build()
            .into();
        let router = format!("{}/", self.config.router.trim_end_matches('/'));
        let (next, seen) = (AtomicUsize::new(0), Mutex::new(Vec::new()));
        let ask = || {
            while let Some(app) = apps.get(next.fetch_add(1, Ordering::SeqCst)) {
                let Some(limit) = limit() else { return };
                let at = self.apps.now().as_millis();
                let request =
                    http.get(&router).header("host", &app.host).header("user-agent", UPTIME_USER_AGENT);
                let request = request.header(LOCAL_KEY_HEADER, &key);
                let saw = match request.config().timeout_global(Some(limit)).build().call() {
                    Ok(answer) if answer.headers().contains_key(FROZEN_HEADER) => Saw::Asleep,
                    Ok(answer) if answer.status().as_u16() < 500 => Saw::Answers,
                    _ => Saw::Silent,
                };
                seen.lock().unwrap_or_else(PoisonError::into_inner).push((app, saw, at));
            }
        };
        std::thread::scope(|scope| {
            for _ in 0..AT_ONCE.min(apps.len()) {
                scope.spawn(ask);
            }
        });
        seen.into_inner().unwrap_or_else(PoisonError::into_inner)
    }
}

/// What every call at `now` says of the apps of the agent on `data_dir`: which stopped answering after the release it
/// runs, of those its routing table still has here.
pub(crate) fn silent(data_dir: &Path, now: u64) -> Option<AppsSilent> {
    // `due` says why one cannot be read.
    let note = read(&path(data_dir)).ok()??;
    // Read for each call, and in most hours no app is silent: the table is read only when one is.
    if !note.says_any() {
        return None;
    }
    note.silent(VERSION, now, &served(&crate::last_routes(data_dir)?))
}

fn path(data_dir: &Path) -> PathBuf {
    data_dir.join("releases").join(NOTE)
}

/// The note at `path`: none where there is none, or what is there is no note.
fn read(path: &Path) -> std::io::Result<Option<Note>> {
    Ok(read_if_there(path)?.and_then(|held| serde_json::from_slice(&held).ok()))
}

/// Writes `note` whole, on the disk before it takes the place of the one there: a power cut leaves one or the other.
fn write(path: &Path, note: &Note) -> std::io::Result<()> {
    use std::io::Write as _;
    let fresh = path.with_file_name(format!(".{NOTE}.new"));
    let mut file = std::fs::File::create(&fresh)?;
    file.write_all(&serde_json::to_vec(note).map_err(std::io::Error::other)?)?;
    file.sync_all()?;
    std::fs::rename(&fresh, path)
}

#[cfg(test)]
#[path = "after_release_tests.rs"]
mod tests;
