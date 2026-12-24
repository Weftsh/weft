//! What an app did in a minute (decision 0054): its requests by status class, how long their answers took, the
//! bytes they sent, and what it used. The router counts requests and keeps their latencies in a histogram whose
//! buckets are a sixteenth of a power of two apart, so a quantile read from it is within a thirty-second (3%) of
//! the truth;
//! the agent adds CPU and memory. Minutes of one app on one server are summed across deployments and servers as
//! they are read.

use std::cmp::Ordering;
use std::collections::BTreeMap;

/// What one instance of an app held, beside what it was held to: how near its limit it is.
#[derive(Debug, Clone, Copy, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
pub struct Fullness {
    /// The memory it used without its file cache, in megabytes.
    pub used_mb: u64,
    /// The memory it was held to, in megabytes.
    pub limit_mb: u64,
}

impl Fullness {
    /// Which of two is nearer its own limit.
    #[must_use]
    pub fn by_share(&self, other: &Self) -> Ordering {
        let across = |used: u64, limit: u64| u128::from(used) * u128::from(limit);
        across(self.used_mb, other.limit_mb).cmp(&across(other.used_mb, self.limit_mb))
    }

    /// The nearer its limit of two that may not have been measured.
    #[must_use]
    pub fn fuller(a: Option<Self>, b: Option<Self>) -> Option<Self> {
        a.into_iter().chain(b).max_by(Self::by_share)
    }
}

/// What one app did in one minute on one server, or several summed (`plus`).
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
pub struct MinuteTotals {
    /// Requests answered.
    pub requests: u64,
    /// Answered `1xx` or `2xx`.
    pub ok: u64,
    /// Answered `3xx`.
    pub redirects: u64,
    /// Answered `4xx`.
    pub client_errors: u64,
    /// Answered `5xx`.
    pub server_errors: u64,
    /// Half the answers' heads were ready within this many microseconds.
    pub p50_us: u64,
    /// 95 in 100 were ready within this many.
    pub p95_us: u64,
    /// The bytes of the answers' bodies.
    pub bytes_out: u64,
    /// CPU time the app's processes used, in milliseconds; absent where the runtime cannot tell.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub cpu_ms: Option<u64>,
    /// The most memory its processes held at once, in megabytes; absent where the runtime cannot tell.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub memory_mb: Option<u64>,
    /// The fullest of its instances when read, the one nearest its own limit; absent where the runtime cannot tell.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub fullest: Option<Fullness>,
}

impl MinuteTotals {
    /// Counts one answer with `status`.
    pub fn count(&mut self, status: u16) {
        self.requests = self.requests.saturating_add(1);
        let class = match status {
            300..=399 => &mut self.redirects,
            400..=499 => &mut self.client_errors,
            500..=599 => &mut self.server_errors,
            _ => &mut self.ok,
        };
        *class = class.saturating_add(1);
    }

    /// Two minutes' worth as one: counts, bytes, CPU and memory add up; latencies are the higher of the two,
    /// which is exact when only one of them saw requests (an app on one server), and the fullest is the fuller.
    #[must_use]
    pub fn plus(self, other: Self) -> Self {
        let sum = |a: Option<u64>, b: Option<u64>| match (a, b) {
            (Some(a), Some(b)) => Some(a.saturating_add(b)),
            (a, b) => a.or(b),
        };
        Self {
            requests: self.requests.saturating_add(other.requests),
            ok: self.ok.saturating_add(other.ok),
            redirects: self.redirects.saturating_add(other.redirects),
            client_errors: self.client_errors.saturating_add(other.client_errors),
            server_errors: self.server_errors.saturating_add(other.server_errors),
            p50_us: self.p50_us.max(other.p50_us),
            p95_us: self.p95_us.max(other.p95_us),
            bytes_out: self.bytes_out.saturating_add(other.bytes_out),
            cpu_ms: sum(self.cpu_ms, other.cpu_ms),
            memory_mb: sum(self.memory_mb, other.memory_mb),
            fullest: Fullness::fuller(self.fullest, other.fullest),
        }
    }
}

/// How many latencies fell in each bucket: a bucket's bounds are a sixteenth of a power of two apart. Written as a
/// map of bucket to count, so a server can keep a minute's and add minutes up later (`merge`) as if counted at once.
#[derive(Debug, Clone, Default, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
#[serde(from = "BTreeMap<u16, u64>", into = "BTreeMap<u16, u64>")]
pub struct Latencies {
    buckets: BTreeMap<u16, u64>,
    total: u64,
}

/// Values below this have a bucket each.
const EXACT: u64 = 16;

fn bucket(value: u64) -> u16 {
    if value < EXACT {
        return u16::try_from(value).unwrap_or(0);
    }
    let exponent = 63 - u64::from(value.leading_zeros());
    let shift = exponent - 4;
    let mantissa = (value >> shift) & 15;
    u16::try_from(EXACT + shift * 16 + mantissa).unwrap_or(u16::MAX)
}

/// The middle of a bucket's values.
fn middle(index: u16) -> u64 {
    let index = u64::from(index);
    if index < EXACT {
        return index;
    }
    let shift = (index - EXACT) / 16;
    let mantissa = (index - EXACT) % 16;
    let low = (16 + mantissa) << shift;
    low.saturating_add(((1_u64 << shift) - 1) / 2)
}

impl From<BTreeMap<u16, u64>> for Latencies {
    fn from(buckets: BTreeMap<u16, u64>) -> Self {
        let total = buckets.values().fold(0_u64, |sum, count| sum.saturating_add(*count));
        Self { buckets, total }
    }
}

impl From<Latencies> for BTreeMap<u16, u64> {
    fn from(latencies: Latencies) -> Self {
        latencies.buckets
    }
}

impl Latencies {
    pub fn record(&mut self, micros: u64) {
        let count = self.buckets.entry(bucket(micros)).or_default();
        *count = count.saturating_add(1);
        self.total = self.total.saturating_add(1);
    }

    /// Adds what `other` recorded, as if recorded here.
    pub fn merge(&mut self, other: &Self) {
        for (index, count) in &other.buckets {
            let mine = self.buckets.entry(*index).or_default();
            *mine = mine.saturating_add(*count);
        }
        self.total = self.total.saturating_add(other.total);
    }

    /// How many latencies it holds.
    #[must_use]
    pub const fn total(&self) -> u64 {
        self.total
    }

    /// The latency `percent` in 100 were within, in microseconds; 0 with none recorded.
    #[must_use]
    pub fn quantile(&self, percent: u64) -> u64 {
        if self.total == 0 {
            return 0;
        }
        let rank = (self.total.saturating_mul(percent.min(100))).div_ceil(100).max(1);
        let mut seen = 0_u64;
        for (index, count) in &self.buckets {
            seen = seen.saturating_add(*count);
            if seen >= rank {
                return middle(*index);
            }
        }
        self.buckets.keys().next_back().map_or(0, |index| middle(*index))
    }
}

#[cfg(test)]
#[path = "metrics_tests.rs"]
mod tests;
