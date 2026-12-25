//! What a server notes of its apps around a release (decision 0069): which answered just before it took it, and since
//! when each of them has not, looked at again after. The rules alone: no I/O, and the time is given (`after_release`
//! asks the apps and keeps the note).
//!
//! In doubt an app is let go of, and never counts again: a wrong word here sends a team's servers back from a good
//! release.

use serde::{Deserialize, Serialize};
use weft_contracts::{AppsSilent, RoutingTable};

/// How long after its first answered call on a release a server looks: the hour the control plane listens for.
pub(crate) const LOOKED_FOR_MS: u64 = 3_600_000;
/// How long an app does not answer before the server says so.
pub(crate) const SILENT_MS: u64 = 600_000;

/// An app the routing table has here: one project's one revision, and a host it answers at.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct Served {
    pub(crate) project: String,
    pub(crate) revision: String,
    pub(crate) host: String,
}

/// What an app said when asked.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum Saw {
    /// Any status below 500, a redirect or a refusal too.
    Answers,
    /// 500 or above, or nothing in time.
    Silent,
    /// The router answered that it is asleep, and left it so.
    Asleep,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
struct App {
    project: String,
    revision: String,
    /// When the first of the looks in a row that it did not answer was, in milliseconds.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    silent_since: Option<u64>,
    /// Whether it is said to have stopped answering, until it answers again.
    #[serde(default)]
    said: bool,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub(crate) struct Note {
    /// The release the apps answered before.
    version: String,
    /// When it was made, in milliseconds: with the release, what tells one note from another.
    noted_at: u64,
    /// The first call answered on the release, from which the hour runs.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    first_call: Option<u64>,
    apps: Vec<App>,
}

impl Note {
    /// The note of a server about to take `version`, whose apps `answer`.
    pub(crate) fn before(version: &str, now: u64, answer: impl IntoIterator<Item = Served>) -> Self {
        let app =
            |Served { project, revision, .. }| App { project, revision, silent_since: None, said: false };
        let apps = answer.into_iter().map(app).collect();
        Self { version: version.to_owned(), noted_at: now, first_call: None, apps }
    }

    pub(crate) fn is_of(&self, version: &str) -> bool {
        self.version == version
    }

    /// Whether `other` is this note, whatever was seen since.
    pub(crate) fn is(&self, other: &Self) -> bool {
        (&self.version, self.noted_at) == (&other.version, other.noted_at)
    }

    /// A call was answered: the hour runs from the first.
    pub(crate) fn called_in(&mut self, now: u64) {
        self.first_call.get_or_insert(now);
    }

    /// Whether the apps are looked at: from the first call on, until the hour is over.
    pub(crate) fn looks(&self, now: u64) -> bool {
        self.first_call.is_some() && !self.is_over(now)
    }

    pub(crate) fn is_over(&self, now: u64) -> bool {
        self.first_call.is_some_and(|first| now.saturating_sub(first) >= LOOKED_FOR_MS)
    }

    pub(crate) fn names(&self, served: &Served) -> bool {
        self.apps.iter().any(|app| app.is(served))
    }

    /// Lets go of each app that is not in `served`: deployed again, moving, removed, or stopped here.
    pub(crate) fn keep(&mut self, served: &[Served]) {
        self.apps.retain(|app| served.iter().any(|served| app.is(served)));
    }

    /// `served` was asked at `at`. True when that makes it one that stopped answering.
    pub(crate) fn saw(&mut self, served: &Served, saw: Saw, at: u64) -> bool {
        if saw == Saw::Asleep {
            self.apps.retain(|app| !app.is(served));
            return false;
        }
        let Some(app) = self.apps.iter_mut().find(|app| app.is(served)) else { return false };
        if saw == Saw::Answers {
            (app.silent_since, app.said) = (None, false);
            return false;
        }
        let since = *app.silent_since.get_or_insert(at);
        let before = app.said;
        app.said |= at.saturating_sub(since) >= SILENT_MS;
        app.said && !before
    }

    pub(crate) fn says_any(&self) -> bool {
        self.apps.iter().any(|app| app.said)
    }

    /// What a server that runs `version` says at `now` of those of its apps that are still `served` here.
    pub(crate) fn silent(&self, version: &str, now: u64, served: &[Served]) -> Option<AppsSilent> {
        if !self.is_of(version) || !self.looks(now) {
            return None;
        }
        let silent = self.apps.iter().filter(|app| app.said && served.iter().any(|served| app.is(served)));
        let projects: std::collections::BTreeSet<&str> = silent.map(|app| app.project.as_str()).collect();
        let named: Vec<_> = projects.into_iter().map(Into::into).collect();
        (!named.is_empty()).then(|| AppsSilent { version: version.into(), projects: named.into() })
    }
}

impl App {
    fn is(&self, served: &Served) -> bool {
        self.project == served.project && self.revision == served.revision
    }
}

/// The apps `table` has here, once each: none that is moving, by any of its hosts, and no private project's, which
/// answers no visitor.
pub(crate) fn served(table: &RoutingTable) -> Vec<Served> {
    let mut apps: Vec<Served> = Vec::new();
    for route in &table.routes {
        let same = |project: &str, revision: &str| project == route.project && revision == route.revision;
        let moves = table.routes.iter().any(|r| same(&r.project, &r.revision) && r.moving.is_some());
        if !moves && !apps.iter().any(|app| same(&app.project, &app.revision)) {
            let (project, revision) = (route.project.clone(), route.revision.clone());
            apps.push(Served { project, revision, host: route.host.clone() });
        }
    }
    apps
}

#[cfg(test)]
#[path = "answered_tests.rs"]
mod tests;
