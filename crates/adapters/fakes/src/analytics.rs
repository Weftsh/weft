//! Analytics in memory: what was captured, for tests to read. Clones share what they record.

use std::sync::{Arc, Mutex};

use weft_domain::Captured;
use weft_ports::{Analytics, AnalyticsError};

use crate::lock;

#[derive(Debug, Clone, Default)]
pub struct RecordingAnalytics(Arc<Mutex<Vec<Captured>>>);

impl RecordingAnalytics {
    /// Everything captured so far, in order.
    pub fn captured(&self) -> Vec<Captured> {
        lock(&self.0).clone()
    }
}

impl Analytics for RecordingAnalytics {
    async fn capture(&self, events: Vec<Captured>) -> Result<(), AnalyticsError> {
        lock(&self.0).extend(events);
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    weft_testkit::analytics_contract!((RecordingAnalytics::default(), ()));
}
