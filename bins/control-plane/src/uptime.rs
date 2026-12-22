//! The uptime loop (decision 0055, `specs/tla/Uptime.tla`): every production checked from outside once a minute,
//! on every control plane that runs, with no lock between them, since each minute's check is claimed in the
//! store before it is made. A production that goes down or comes back is written once to its team's activity log
//! (by the use case) and sent as an analytics event (here).

use std::collections::{BTreeMap, BTreeSet};
use std::sync::Arc;
use std::time::Duration;

use tokio::sync::Semaphore;
use weft_adapter_fetch::HttpProbe;
use weft_application::{Checked, Uptime};
use weft_domain::{CHECK_MINUTE_MS, Project, ProjectId, UptimeChange};
use weft_ports::{AbuseStore, Clock, UptimeProbe};

use crate::side_by_side::side_by_side;
use crate::state::{AppState, Stores};

/// The analytics events of a production going down and coming back.
pub const PRODUCTION_DOWN: &str = "production_down";
pub const PRODUCTION_UP: &str = "production_up";

/// The most productions checked together, each a socket for up to ten seconds: 3,000 a minute where none answers,
/// and every one that does answer is done in well under a second.
const MOST_AT_ONCE: usize = 500;

/// The uptime use case over this control plane's stores.
pub type UptimeOf<'a, S> = Uptime<
    'a,
    <S as Stores>::Projects,
    <S as Stores>::Deployments,
    <S as Stores>::Uptime,
    dyn Clock,
    AppState<S>,
>;

impl<S: Stores> AppState<S> {
    pub fn uptime(&self) -> UptimeOf<'_, S> {
        Uptime {
            projects: &*self.projects,
            deployments: &*self.deployments,
            store: &*self.uptime,
            clock: &*self.clock,
            platform_domain: &self.domains.platform,
            canonical: self,
        }
    }
}

/// How checks reach production: from the internet, to public addresses only; or every one to `via`
/// (`WEFT_UPTIME_VIA`, `http://<address>:<port>`) with production's name as its host, for an operator whose
/// control plane and server share a machine or a private network.
pub fn probe(via: Option<&str>) -> Result<HttpProbe, String> {
    match via.filter(|via| !via.is_empty()) {
        Some(via) => HttpProbe::via(via),
        None => HttpProbe::new().map_err(|e| e.to_string()),
    }
}

/// One check of every production not yet checked this minute, side by side: what each found, or why it could
/// not be made. One project's failure never keeps the others from their check.
pub async fn check_every_production<S: Stores, B: UptimeProbe + 'static>(
    state: &AppState<S>,
    probe: &Arc<B>,
) -> Vec<(Project, Result<Option<Checked>, String>)> {
    let due = match state.uptime().due().await {
        Ok(due) => due,
        Err(error) => {
            eprintln!("uptime: {error}");
            return Vec::new();
        }
    };
    // A project taken down (decision 0089) has no name in DNS and no route: a check would find it down and tell its
    // team so, when they were already told why. It is checked again once it is put back.
    let taken_down: BTreeSet<ProjectId> = match state.reports.taken_down().await {
        Ok(taken_down) => taken_down.into_iter().map(|t| t.project).collect(),
        Err(error) => {
            eprintln!("uptime: {error}");
            return Vec::new();
        }
    };
    // A private project (decision 0167) has no public address: outside, its names are not in DNS and the router answers
    // them 404, so a check from there would say nothing true of it, and could tell its team it is down.
    let due = due.into_iter().filter(|project| !taken_down.contains(&project.id) && !project.access.private);
    let checks = due.map(|project| {
        let (state, probe) = (state.clone(), Arc::clone(probe));
        async move {
            let checked = state.uptime().check(&project, &*probe, &*state.activity).await;
            if let Ok(Some(Checked { change: Some(change), .. })) = &checked {
                tell(&state, &project, change);
            }
            (project, checked.map_err(|e| e.to_string()))
        }
    });
    side_by_side(&[Arc::new(Semaphore::new(MOST_AT_ONCE))], checks).await.into_iter().flatten().collect()
}

fn tell<S: Stores>(state: &AppState<S>, project: &Project, change: &UptimeChange) {
    let mut properties = BTreeMap::from([("project".to_owned(), project.name.to_string())]);
    let event = match change {
        UptimeChange::Down { reason, .. } => {
            properties.insert("reason".to_owned(), reason.clone());
            PRODUCTION_DOWN
        }
        UptimeChange::Up { down_for, .. } => {
            properties.insert("down_seconds".to_owned(), down_for.as_secs().to_string());
            PRODUCTION_UP
        }
    };
    state.capture(&project.team, event, properties);
}

/// Checks every production a second into each minute until the process stops, saying in its log what
/// changed.
pub async fn run<S: Stores, B: UptimeProbe + 'static>(state: AppState<S>, probe: B) {
    let probe = Arc::new(probe);
    loop {
        let into = state.clock.now().as_millis() % CHECK_MINUTE_MS;
        tokio::time::sleep(Duration::from_millis(CHECK_MINUTE_MS - into + 1_000)).await;
        for (project, checked) in check_every_production(&state, &probe).await {
            match checked {
                Ok(Some(Checked { change: Some(change), .. })) => {
                    eprintln!("uptime: {}: {change:?}", project.name);
                }
                Ok(_) => {}
                Err(error) => eprintln!("uptime: {}: {error}", project.name),
            }
        }
    }
}
