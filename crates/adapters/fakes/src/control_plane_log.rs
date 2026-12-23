//! The control plane's own log in memory: the lines that were sent, for tests to read. Clones share what they record.

use std::sync::{Arc, Mutex};

use weft_domain::log_line::LeavingLine;
use weft_ports::{ControlPlaneLog, ControlPlaneLogError};

use crate::lock;

#[derive(Debug, Clone, Default)]
pub struct RecordingControlPlaneLog(Arc<Mutex<Vec<LeavingLine>>>);

impl RecordingControlPlaneLog {
    /// Every line sent so far, in order.
    pub fn sent(&self) -> Vec<LeavingLine> {
        lock(&self.0).clone()
    }
}

impl ControlPlaneLog for RecordingControlPlaneLog {
    async fn send(&self, lines: Vec<LeavingLine>) -> Result<(), ControlPlaneLogError> {
        lock(&self.0).extend(lines);
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use weft_testkit::control_plane_log::line;

    use super::*;

    weft_testkit::control_plane_log_contract!((RecordingControlPlaneLog::default(), ()));

    #[test]
    fn keeps_every_line_in_the_order_sent() {
        let log = RecordingControlPlaneLog::default();
        weft_testkit::block_on(async {
            log.send(vec![line("one"), line("two")]).await.unwrap();
            log.clone().send(vec![line("three")]).await.unwrap();
        });
        assert_eq!(log.sent(), [line("one"), line("two"), line("three")]);
    }
}
