//! What this server tells the control plane of the apps it serves (decision 0097): each routed revision it serves here,
//! running, idle, frozen or waking, with its last visit and how long it may go unvisited before it freezes. The router
//! says each app's mode and last visit in its load report; what the agent froze itself (`frozen.json`) wins over the
//! router's word, which is a second old; an app with no web process is not frozen by the router, and never freezes.
//!
//! All of it is sent whenever what it says of any app changes (its state, whether its router has seen it, how long it
//! may go unvisited, that it went over its memory), and at least once a minute: the control plane tells the time left before a freeze from the last
//! visit, which is only sent again with one of those.

use std::collections::BTreeMap;
use std::sync::{Mutex, PoisonError};
use std::time::Duration;

use weft_contracts::{
    EndedProject, OverMemoryView, ReportedApp, ReportedStandIn, RouterLoad, RoutingTable, TlsHostStatus,
    Upstreams,
};
use weft_domain::{Awake, ProjectId, ServerApp, Timestamp};

use crate::Agent;
use crate::apps::Apps;

/// How often all of it is sent, changed or not.
const AT_LEAST_EVERY: Duration = Duration::from_secs(60);

/// What the control plane last took of each app, by `<project>/<revision>`, and when: its state word, whether its router
/// had seen it, how long it may go unvisited, what it stands in for (`unbuilt`) and when and how often it went over its
/// memory; plus a digest of each host's TLS/ACME standing (decision 0210), and the stopped projects it said nothing is
/// left of (decision 1829).
#[derive(Debug, Default)]
pub(crate) struct StatesSent(Mutex<Option<LastSent>>);

type Said = (String, bool, Option<u64>, Option<ReportedStandIn>, Option<OverMemoryView>);
type TlsSaid = (String, String, Option<String>);
type LastSent = (BTreeMap<String, Said>, Vec<TlsSaid>, Vec<EndedProject>, Timestamp);

impl StatesSent {
    /// Whether `apps`, `tls` or `ended` says something the control plane has not taken, or it took the last a minute ago
    /// or more.
    fn due(
        &self,
        apps: &[ReportedApp],
        tls: &[TlsHostStatus],
        ended: &[EndedProject],
        now: Timestamp,
    ) -> bool {
        let sent = self.0.lock().unwrap_or_else(PoisonError::into_inner);
        match sent.as_ref() {
            None => true,
            Some((states, tls_sent, ended_sent, at)) => {
                *states != words(apps)
                    || *tls_sent != tls_words(tls)
                    || ended_sent != ended
                    || now.since(*at) >= AT_LEAST_EVERY
            }
        }
    }

    fn took(&self, apps: &[ReportedApp], tls: &[TlsHostStatus], ended: Vec<EndedProject>, now: Timestamp) {
        *self.0.lock().unwrap_or_else(PoisonError::into_inner) =
            Some((words(apps), tls_words(tls), ended, now));
    }

    /// Whether the control plane has not taken that nothing is left of one of `ended`.
    pub(crate) fn lacks(&self, ended: &[EndedProject]) -> bool {
        let sent = self.0.lock().unwrap_or_else(PoisonError::into_inner);
        let sent = sent.as_ref().map(|(_, _, ended, _)| ended.as_slice()).unwrap_or_default();
        ended.iter().any(|project| !sent.contains(project))
    }
}

fn words(apps: &[ReportedApp]) -> BTreeMap<String, Said> {
    apps.iter()
        .map(|app| {
            let stands_in = app.stands_in_for.clone();
            let seen = app.last_visit.is_some();
            let said = (app.state.to_string(), seen, app.freeze_after_seconds, stands_in, app.over_memory);
            (Upstreams::key(&app.project, &app.revision), said)
        })
        .collect()
}

fn tls_words(tls: &[TlsHostStatus]) -> Vec<TlsSaid> {
    tls.iter().map(|t| (t.host.clone(), t.state.clone(), t.detail.clone())).collect()
}

/// Each routed revision `apps` serves here, as it is at `now`, by what the router last said (`load`).
pub(crate) fn serving(
    apps: &Apps,
    table: &RoutingTable,
    load: Option<&RouterLoad>,
    now: Timestamp,
) -> Vec<ReportedApp> {
    // An app moving here is served once it has arrived, and one leaving no more once the router lets go of it.
    let held_back = crate::moves::held_back(table);
    // An app on several hosts freezes only if every one of them lets it, after the longest limit, as the router has it.
    let mut limits: BTreeMap<(&str, &str), Option<u64>> = BTreeMap::new();
    for route in table.every_route() {
        let key = (route.project.as_str(), route.revision.as_str());
        let merged = match limits.get(&key) {
            None => route.freeze_after_seconds,
            Some(known) => known.zip(route.freeze_after_seconds).map(|(a, b)| a.max(b)),
        };
        limits.insert(key, merged);
    }
    let spreads = crate::apps::spread_here(table);
    let mut serving = Vec::new();
    for ((project, revision), limit) in limits {
        let key = Upstreams::key(project, revision);
        let Some(spec) = apps.spec(project, revision).filter(|_| !held_back.contains(&key)) else { continue };
        let Ok(id) = ProjectId::parse(project) else { continue };
        let seen = load.and_then(|load| load.apps.get(&key));
        let awake = match seen.map(|seen| seen.mode.as_str()) {
            // Stopped for filling the disk, kept so until a deploy (decision 0185).
            _ if apps.is_stopped(project, revision) => Awake::Stopped,
            _ if apps.is_frozen(project, revision) => Awake::Frozen,
            Some("frozen") => Awake::Frozen,
            Some("waking") => Awake::Waking,
            // A spread runs once a replica listens; until then its home serves its visitors (decision 0178).
            _ if spreads.contains(&key) && spec.web().is_some() && !apps.listens(project, revision) => {
                Awake::Waking
            }
            _ => Awake::Running,
        };
        let app = ServerApp {
            project: id,
            revision: revision.to_owned(),
            awake,
            last_visit: seen.map(|seen| Timestamp::from_millis(seen.last_visit)),
            freeze_after: limit.filter(|_| spec.web().is_some()).map(Duration::from_secs),
            stands_in_for: None,
            over_memory: apps.last_over_memory(&key, now),
        };
        serving.push(ReportedApp {
            project: project.into(),
            revision: revision.into(),
            // The wire's words are `Awake`'s, with `idle` for a running app nobody has opened for a while: a stopped
            // app is `stopped`, not the `failed` it reads as (decision 0185).
            state: match app.awake {
                Awake::Stopped => Awake::Stopped.as_str(),
                _ => app.state(now).word(),
            }
            .into(),
            last_visit: app.last_visit.map(Timestamp::as_millis),
            freeze_after_seconds: app.freeze_after.map(|after| after.as_secs()),
            stands_in_for: None,
            over_memory: app.over_memory.map(Into::into),
        });
    }
    serving
}

impl Agent {
    /// Tells the control plane what each app this server serves is doing, each host's TLS/ACME standing, and the stopped
    /// projects of which nothing is left here, when that changed or a minute has passed. What it does not take is sent
    /// again next turn.
    pub(crate) fn ship_states(&self) {
        let Some(table) = self.last_routes() else { return };
        let now = self.apps.now();
        let load = self.apps.read_load();
        let mut apps = serving(&self.apps, &table, load.as_ref(), now);
        self.unbuilt.say(&mut apps);
        let tls = load.as_ref().map(|load| load.tls.clone()).unwrap_or_default();
        // Not a reason to send by itself: a spread that starts here is one, and this goes with it.
        let answers_sent_on = load.as_ref().is_some_and(|load| load.answers_sent_on_challenges);
        let ended = self.ended();
        if !self.states.due(&apps, &tls, &ended, now) {
            return;
        }
        match self.client.app_states(apps.clone(), tls.clone(), answers_sent_on, ended.clone()) {
            Ok(()) => self.states.took(&apps, &tls, ended, now),
            Err(error) => {
                tracing::warn!(error = %error.message, "what the apps are doing was not sent, trying again next turn");
            }
        }
    }
}

#[cfg(test)]
#[path = "app_states_tests.rs"]
mod tests;
