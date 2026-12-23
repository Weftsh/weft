//! The `ControlPlaneLog` contract: `weft_testkit::control_plane_log_contract!((log, guard))`. Its lines are of the
//! module `weft-contract` and dated 1970, so a real project's can be found and left out (decision 0125).

use weft_domain::Timestamp;
use weft_domain::log_line::{FieldValue, LeavingLine, Level, LogLine};
use weft_ports::ControlPlaneLog;

/// A line that says `message`, as it leaves.
pub fn line(message: &str) -> LeavingLine {
    LogLine {
        at: Timestamp::from_millis(1_000),
        level: Level::Error,
        module: "weft-contract",
        release: "0.0.0-contract",
        request_id: Some("req_4x7k".to_owned()),
        message: message.to_owned(),
        fields: vec![("status".to_owned(), FieldValue::Whole(503))],
    }
    .leaving()
}

pub async fn takes_a_batch_of_lines(log: &impl ControlPlaneLog) {
    log.send(vec![line("the first line"), line("the second line")]).await.unwrap();
}

pub async fn takes_a_batch_without_lines(log: &impl ControlPlaneLog) {
    log.send(Vec::new()).await.unwrap();
}

#[macro_export]
macro_rules! control_plane_log_contract {
    (async $make:expr, $run:path) => {
        mod control_plane_log_contract {
            #[allow(unused_imports)]
            use super::*;
            $crate::__contract_cases!(control_plane_log; async $make, $run; takes_a_batch_of_lines, takes_a_batch_without_lines);
        }
    };
    ($make:expr) => {
        mod control_plane_log_contract {
            #[allow(unused_imports)]
            use super::*;
            $crate::__contract_cases!(control_plane_log; sync $make; takes_a_batch_of_lines, takes_a_batch_without_lines);
        }
    };
}
