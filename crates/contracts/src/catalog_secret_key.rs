//! The control plane's secret key (decision 0176): where a change of it stands. The operator's alone, with the control
//! plane's own token, as the key guards every team's values. Listed in `OPERATIONS`.

use crate::effect::Effect;
use crate::operations::{Guard, Method, Operation};

pub(crate) const STATUS: Operation = Operation {
    id: "secret_key.status",
    guard: Guard::Operator,
    method: Method::Get,
    path: "/v1/secret-key",
    cli: &["secret-key", "status"],
    mcp_tool: "secret_key_status",
    title: "Show the status of a secret key change",
    effect: Effect::READS,
    summary: "Show where a change of the control plane's secret key stands: the keys it holds, and the values, \
              servers and deployments still under the key before, until it may be removed",
    inputs: &[],
};
