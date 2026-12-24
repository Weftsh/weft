//! Every call to the control plane signed with the server's call key (decision 0181), kept in the data folder, at the
//! control plane's time when this server's clock is more than a minute away from it, so a server whose clock is wrong
//! is never refused for it.

use std::path::Path;
use std::sync::atomic::{AtomicI64, Ordering};

use weft_domain::call_key::{Call, CallSignature, KEY_HEADER, SIGNATURE_HEADER};
use weft_ports::Signer as _;

/// The file in the data folder the call key is kept in, readable by the agent alone. An install removes it.
pub(crate) const FILE: &str = "call-key";

/// How far this server's clock may be from the control plane's before a call is signed at the control plane's time.
const OWN_CLOCK_WITHIN_MS: i64 = 60_000;

const MINUTE_MS: i64 = 60_000;

/// How far the whole minutes added to a date may be from the gap between the clocks before they are counted again: over
/// half a minute, so a gap that sits between two of them does not move what is dated back and forth.
const MINUTES_HELD_WITHIN_MS: i64 = 45_000;

const MONTHS: [&str; 12] =
    ["Jan", "Feb", "Mar", "Apr", "May", "Jun", "Jul", "Aug", "Sep", "Oct", "Nov", "Dec"];

pub(crate) struct CallSigning {
    key: Option<weft_adapter_crypto::CallKey>,
    /// What to add to this server's clock for the control plane's, in milliseconds: 0 while the two are within a minute.
    offset_ms: AtomicI64,
    /// The same, in whole minutes, for what is dated by it (`dated`).
    minutes_ms: AtomicI64,
}

impl std::fmt::Debug for CallSigning {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("CallSigning").field("key", &self.key).finish_non_exhaustive()
    }
}

impl CallSigning {
    /// Signing with the key kept in `data_dir`, made there first. Where none can be kept, calls go unsigned, which a
    /// control plane that bound a key for this server refuses, and the agent says why as it starts.
    pub(crate) fn at(data_dir: &Path) -> Self {
        let path = data_dir.join(FILE);
        let key = weft_adapter_crypto::CallKey::kept_at(&path);
        if let Err(error) = &key {
            tracing::warn!(path = %path.display(), %error, "no call key can be kept: this agent's calls go unsigned");
        }
        Self { key: key.ok(), offset_ms: AtomicI64::new(0), minutes_ms: AtomicI64::new(0) }
    }

    /// The headers that sign a call to `path` (with its query) with `body`, carrying `authorization`: the key's, then
    /// the time's and signature's. None where there is no key.
    pub(crate) fn headers(
        &self,
        method: &str,
        path: &str,
        body: &[u8],
        authorization: &str,
    ) -> Vec<(&'static str, String)> {
        let Some(key) = &self.key else { return Vec::new() };
        let at_ms = self.now_ms(local_ms());
        let body_sha256 = weft_adapter_crypto::sha256_hex(body);
        let message = Call { method, path, at_ms, body_sha256: &body_sha256, authorization }.message();
        let signature = CallSignature { at_ms, signature: key.sign(&message) };
        vec![(KEY_HEADER, key.public_key()), (SIGNATURE_HEADER, signature.write())]
    }

    /// Takes the control plane's time from an answer's `Date` header.
    pub(crate) fn heard(&self, headers: &ureq::http::HeaderMap) {
        let date = headers.get("date").and_then(|value| value.to_str().ok()).and_then(http_date_ms);
        if let Some(date) = date {
            self.heard_at(date, local_ms());
        }
    }

    /// The control plane said it was `theirs` when this server's clock read `ours`. A `Date` header has whole seconds,
    /// so within a minute this server's own clock is kept; further, the gap is added to it until an answer says less.
    pub(crate) fn heard_at(&self, theirs: u64, ours: u64) {
        // The control plane's second had begun when it wrote it: half a second in, on the whole.
        let theirs = i64::try_from(theirs.saturating_add(500)).unwrap_or(i64::MAX);
        let gap = theirs.saturating_sub(i64::try_from(ours).unwrap_or(i64::MAX));
        let offset = if gap.abs() > OWN_CLOCK_WITHIN_MS { gap } else { 0 };
        self.offset_ms.store(offset, Ordering::Relaxed);
        if gap.saturating_sub(self.minutes_ms.load(Ordering::Relaxed)).saturating_abs()
            > MINUTES_HELD_WITHIN_MS
        {
            let minutes = gap.saturating_add(MINUTE_MS / 2).div_euclid(MINUTE_MS);
            self.minutes_ms.store(minutes.saturating_mul(MINUTE_MS), Ordering::Relaxed);
        }
    }

    /// The time to sign at when this server's clock reads `ours`.
    fn now_ms(&self, ours: u64) -> u64 {
        ours.saturating_add_signed(self.offset_ms.load(Ordering::Relaxed))
    }

    /// A moment of this server's clock, `ours`, by the control plane's, to the minute: a minute of an app's stays one, and
    /// two that follow each other still do.
    pub(crate) fn dated(&self, ours: u64) -> u64 {
        ours.saturating_add_signed(self.minutes_ms.load(Ordering::Relaxed))
    }
}

/// The wall clock, in milliseconds since the Unix epoch.
fn local_ms() -> u64 {
    let now = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).unwrap_or_default();
    u64::try_from(now.as_millis()).unwrap_or(u64::MAX)
}

/// An HTTP date as a server writes one (`Sun, 06 Nov 1994 08:49:37 GMT`, RFC 9110's IMF-fixdate), in milliseconds since
/// the Unix epoch; `None` for anything else.
fn http_date_ms(text: &str) -> Option<u64> {
    let parts: Vec<&str> = text.split(' ').collect();
    let [_weekday, day, month, year, time, "GMT"] = parts.as_slice() else { return None };
    let month = MONTHS.iter().position(|name| name == month)?;
    let (day, year): (u32, i64) = (day.parse().ok()?, year.parse().ok()?);
    let clock: Vec<&str> = time.split(':').collect();
    let [hours, minutes, seconds] = clock.as_slice() else { return None };
    let (hours, minutes, seconds): (i64, i64, i64) =
        (hours.parse().ok()?, minutes.parse().ok()?, seconds.parse().ok()?);
    if !(1..=31).contains(&day) || hours > 23 || minutes > 59 || seconds > 60 {
        return None;
    }
    let days = days_from_civil(year, u32::try_from(month).ok()?.saturating_add(1), day);
    let seconds = days.checked_mul(86_400)?.checked_add(hours * 3_600 + minutes * 60 + seconds)?;
    u64::try_from(seconds).ok()?.checked_mul(1_000)
}

/// Days since 1970-01-01 of a date in the proleptic Gregorian calendar (Howard Hinnant's `days_from_civil`).
fn days_from_civil(year: i64, month: u32, day: u32) -> i64 {
    let year = if month <= 2 { year - 1 } else { year };
    let era = year.div_euclid(400);
    let year_of_era = year - era * 400;
    let day_of_year = (153 * ((i64::from(month) + 9) % 12) + 2) / 5 + i64::from(day) - 1;
    let day_of_era = year_of_era * 365 + year_of_era / 4 - year_of_era / 100 + day_of_year;
    era * 146_097 + day_of_era - 719_468
}

#[cfg(test)]
#[path = "call_signing_tests.rs"]
mod tests;
