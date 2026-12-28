//! What a dry run of the autoscaler says in the activity log.

use weft_domain::Scaling;

/// What a decision would do, in the activity log's words.
pub(crate) fn would(decision: &Scaling, kind: &str) -> String {
    match decision {
        Scaling::ScaleOut => format!("would add a server in {kind}"),
        Scaling::Drain(id) => format!("would move apps off {id} and remove it"),
        Scaling::Undrain(id) => format!("would keep {id}, which was being removed"),
        Scaling::Destroy(id) => format!("would destroy {id}"),
        Scaling::Relieve { from, to, .. } | Scaling::Even { from, to, .. } => {
            format!("would move an app off {from} to {to}")
        }
        Scaling::Spread { from, to, .. } => format!("would spread an app from {from} to {to}"),
        Scaling::EndSpread { server, .. } => format!("would end an app's spread on {server}"),
        Scaling::Hold(reason) => format!("would hold: {reason:?}"),
    }
}
