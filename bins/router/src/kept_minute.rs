//! A minute of a project's full metrics as its server keeps it (decision 0099): one deployment's requests, latencies
//! as the histogram they were counted in, its busiest routes and its slowest requests, a line of
//! `<data>/metrics/<project>/<day>.jsonl`; and a period of such minutes added up into what the router answers.

use std::collections::BTreeMap;

use serde::{Deserialize, Serialize};
use weft_contracts::{FullMetrics, MetricsPoint, SLOWEST_REQUESTS, SlowRequest, busiest};
use weft_domain::{Latencies, MinuteTotals, OTHER_ROUTES};

/// How many routes a kept minute names; the rest are added up as `(other)`.
const KEPT_ROUTES: usize = 20;

/// How many of its slowest requests a minute keeps.
pub(crate) const KEPT_SLOWEST: usize = 5;

/// Requests counted together: their totals, and their latencies to read quantiles from.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub(crate) struct Counted {
    pub(crate) totals: MinuteTotals,
    pub(crate) latencies: Latencies,
}

impl Counted {
    /// Counts one answer with `status`, its head ready `micros` after the request came in.
    pub(crate) fn count(&mut self, status: u16, micros: u64) {
        self.totals.count(status);
        self.latencies.record(micros);
        self.settle();
    }

    /// Adds `other` in: counts and bytes add, and quantiles are read again from both latencies.
    pub(crate) fn add(&mut self, other: &Self) {
        self.totals = self.totals.plus(other.totals);
        self.latencies.merge(&other.latencies);
        self.settle();
    }

    fn settle(&mut self) {
        self.totals.p50_us = self.latencies.quantile(50);
        self.totals.p95_us = self.latencies.quantile(95);
    }
}

/// One deployment's minute, as kept.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub(crate) struct KeptMinute {
    /// Its start, in milliseconds since the Unix epoch.
    pub(crate) minute: u64,
    pub(crate) revision: String,
    pub(crate) all: Counted,
    pub(crate) routes: Vec<KeptRoute>,
    pub(crate) slowest: Vec<SlowRequest>,
    /// The router that kept it (its meter's mark), so the one after it, which keeps what it counted of the same
    /// minute in a line of its own, can tell its own lines from those: 0 where it was not said.
    #[serde(default, skip_serializing_if = "is_zero")]
    pub(crate) by: u64,
}

#[allow(clippy::trivially_copy_pass_by_ref)]
fn is_zero(by: &u64) -> bool {
    *by == 0
}

#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub(crate) struct KeptRoute {
    pub(crate) route: String,
    pub(crate) counted: Counted,
}

impl KeptMinute {
    /// What is kept of a minute counted with `routes`: its 20 busiest, and the rest added up as `(other)`.
    pub(crate) fn of(
        minute: u64,
        revision: &str,
        all: &Counted,
        routes: &BTreeMap<String, Counted>,
        slowest: &[SlowRequest],
    ) -> Self {
        let mut by_requests: Vec<(&String, &Counted)> = routes.iter().collect();
        by_requests.sort_by(|a, b| b.1.totals.requests.cmp(&a.1.totals.requests).then_with(|| a.0.cmp(b.0)));
        let mut kept: Vec<KeptRoute> = Vec::new();
        let mut other = Counted::default();
        for (route, counted) in by_requests {
            if kept.len() < KEPT_ROUTES && route != OTHER_ROUTES {
                kept.push(KeptRoute { route: route.clone(), counted: counted.clone() });
            } else {
                other.add(counted);
            }
        }
        if other.totals.requests > 0 {
            kept.push(KeptRoute { route: OTHER_ROUTES.to_owned(), counted: other });
        }
        Self {
            minute,
            revision: revision.to_owned(),
            all: all.clone(),
            routes: kept,
            slowest: slowest.to_vec(),
            by: 0,
        }
    }
}

/// Keeps `request` among `slowest` if it is one of a minute's `KEPT_SLOWEST` slowest, slowest first.
pub(crate) fn note_slow(slowest: &mut Vec<SlowRequest>, request: SlowRequest) {
    if slowest.len() == KEPT_SLOWEST && slowest.last().is_some_and(|last| last.micros >= request.micros) {
        return;
    }
    slowest.push(request);
    slowest.sort_by(|a, b| b.micros.cmp(&a.micros).then(a.at.cmp(&b.at)));
    slowest.truncate(KEPT_SLOWEST);
}

/// The minutes from `from` to `to` (milliseconds) added up, a point per `step`: each point's and route's quantiles
/// read from all their latencies at once.
pub(crate) fn full(
    minutes: impl IntoIterator<Item = KeptMinute>,
    from: u64,
    to: u64,
    step: u64,
) -> FullMetrics {
    let step = step.max(60_000);
    let mut points: BTreeMap<u64, Counted> = BTreeMap::new();
    let mut routes: BTreeMap<String, Counted> = BTreeMap::new();
    let mut slowest: Vec<SlowRequest> = Vec::new();
    for minute in minutes {
        if minute.minute.saturating_add(60_000) <= from || minute.minute > to {
            continue;
        }
        points.entry(minute.minute - minute.minute % step).or_default().add(&minute.all);
        for route in &minute.routes {
            routes.entry(route.route.clone()).or_default().add(&route.counted);
        }
        slowest.extend(minute.slowest);
    }
    slowest.sort_by(|a, b| b.micros.cmp(&a.micros).then(a.at.cmp(&b.at)));
    slowest.truncate(SLOWEST_REQUESTS);
    FullMetrics {
        from,
        to,
        step,
        points: points.into_iter().map(|(at, counted)| MetricsPoint { at, totals: counted.totals }).collect(),
        routes: busiest(routes.into_iter().map(|(route, counted)| (route, counted.totals)).collect()),
        slowest,
    }
}

#[cfg(test)]
#[path = "kept_minute_tests.rs"]
mod tests;
