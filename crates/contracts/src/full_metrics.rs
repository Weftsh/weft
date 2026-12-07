//! A project's full metrics (decision 0099): what each server's router counted of it, kept on that server for 14
//! days, and read from the router with a grant the control plane signs (`router_grant`). Each server answers for
//! itself; whoever reads several adds them up (`plus`).

use std::collections::BTreeMap;

use serde::{Deserialize, Serialize};
use weft_domain::MinuteTotals;

/// Where a server's router answers a project's full metrics, on any host it routes for it.
pub const METRICS_PATH: &str = "/.weft/metrics";

/// Where, under a server's data directory, each project's minutes are kept: `metrics/<project>/<day>.jsonl`.
pub const METRICS_DIR: &str = "metrics";

/// How many days of minutes a server keeps.
pub const KEPT_METRICS_DAYS: u64 = 14;

/// The longest period a router answers for, in minutes: all it keeps.
pub const LONGEST_METRICS_MINUTES: u64 = KEPT_METRICS_DAYS * 1_440;

/// The period a router answers for when none is asked: a day.
pub const DEFAULT_METRICS_MINUTES: u64 = 1_440;

/// How many of a period's routes an answer names, busiest first.
pub const BUSIEST_ROUTES: usize = 50;

/// How many of a period's requests an answer names, slowest first.
pub const SLOWEST_REQUESTS: usize = 20;

/// The most points a period is drawn with.
const MOST_POINTS: u64 = 360;

/// The step, in milliseconds, a period of `minutes` is drawn with: the smallest of 1, 5, 15 or 60 minutes that gives
/// no more than 360 points.
#[must_use]
pub fn metrics_step(minutes: u64) -> u64 {
    let step = [1, 5, 15, 60].into_iter().find(|step| minutes.div_ceil(*step) <= MOST_POINTS).unwrap_or(60);
    step * 60_000
}

/// What a router answers: a period of a project's minutes on its server.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize, utoipa::ToSchema)]
pub struct FullMetrics {
    /// Where the period starts and ends, in milliseconds since the Unix epoch.
    pub from: u64,
    pub to: u64,
    /// How long each point is, in milliseconds.
    pub step: u64,
    /// The steps that saw requests, oldest first.
    pub points: Vec<MetricsPoint>,
    /// The busiest routes over the period, busiest first.
    pub routes: Vec<RouteTotals>,
    /// The slowest requests over the period, slowest first.
    pub slowest: Vec<SlowRequest>,
}

/// One step of a period, all its deployments' requests added up.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, utoipa::ToSchema)]
pub struct MetricsPoint {
    /// Where it starts, in milliseconds since the Unix epoch.
    pub at: u64,
    #[schema(value_type = crate::schemas::MinuteTotalsShape)]
    pub totals: MinuteTotals,
}

/// One route's requests over a period: its path, with what looks like an id made `:id` (or `(other)`, every route a
/// minute did not keep).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, utoipa::ToSchema)]
pub struct RouteTotals {
    pub route: String,
    #[schema(value_type = crate::schemas::MinuteTotalsShape)]
    pub totals: MinuteTotals,
}

/// One request, among the slowest of its minute.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, utoipa::ToSchema)]
pub struct SlowRequest {
    /// When its head was ready, in milliseconds since the Unix epoch.
    pub at: u64,
    pub deployment: String,
    pub method: String,
    /// Its path, never its query.
    pub path: String,
    pub status: u16,
    /// How long its head took, in microseconds.
    pub micros: u64,
}

impl FullMetrics {
    /// The period's requests, added up.
    #[must_use]
    pub fn totals(&self) -> MinuteTotals {
        self.points.iter().fold(MinuteTotals::default(), |sum, point| sum.plus(point.totals))
    }

    /// Two servers' answers for the same period as one: points and routes added up (`MinuteTotals::plus`), the
    /// slowest of both, each list held to what one answer names.
    #[must_use]
    pub fn plus(self, other: Self) -> Self {
        let mut points: BTreeMap<u64, MinuteTotals> = BTreeMap::new();
        for point in self.points.into_iter().chain(other.points) {
            let sum = points.entry(point.at).or_default();
            *sum = sum.plus(point.totals);
        }
        let mut routes: BTreeMap<String, MinuteTotals> = BTreeMap::new();
        for route in self.routes.into_iter().chain(other.routes) {
            let sum = routes.entry(route.route).or_default();
            *sum = sum.plus(route.totals);
        }
        let mut slowest: Vec<SlowRequest> = self.slowest.into_iter().chain(other.slowest).collect();
        slowest.sort_by(|a, b| b.micros.cmp(&a.micros).then(a.at.cmp(&b.at)));
        slowest.truncate(SLOWEST_REQUESTS);
        Self {
            from: self.from.min(other.from),
            to: self.to.max(other.to),
            step: self.step.max(other.step),
            points: points.into_iter().map(|(at, totals)| MetricsPoint { at, totals }).collect(),
            routes: busiest(routes),
            slowest,
        }
    }
}

/// The busiest of `routes`, busiest first, held to `BUSIEST_ROUTES`; ties by name.
#[must_use]
pub fn busiest(routes: BTreeMap<String, MinuteTotals>) -> Vec<RouteTotals> {
    let mut routes: Vec<RouteTotals> =
        routes.into_iter().map(|(route, totals)| RouteTotals { route, totals }).collect();
    routes.sort_by(|a, b| b.totals.requests.cmp(&a.totals.requests).then_with(|| a.route.cmp(&b.route)));
    routes.truncate(BUSIEST_ROUTES);
    routes
}

#[cfg(test)]
#[path = "full_metrics_tests.rs"]
mod tests;
