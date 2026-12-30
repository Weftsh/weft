//! What Weft's demo team answers (decision 2431). It is a list, so that an operation is out until somebody puts it in with
//! a sample to answer: a new one is refused the demo until it is named here.

use crate::Operation;

/// The operations the demo answers, each from samples in the control plane's code (`bins/control-plane/src/demo`).
const ANSWERS: &[&str] =
    &["auth.whoami", "projects.list", "projects.get", "deployments.list", "deployments.logs"];

/// Whether the demo answers `op`.
#[must_use]
pub fn answers(op: &Operation) -> bool {
    ANSWERS.contains(&op.id)
}

/// What the demo says of itself, wherever it says who is asking.
pub const SAID: &str =
    "This is Weft's demo team: all of it is made-up sample data, and nothing in it can be changed.";

/// Says, on the 401 `auth.whoami` gives a browser nobody is signed in to, that there is a demo to look around.
pub const OFFERED_HEADER: &str = "x-weft-demo";

/// The domain the demo's apps have their addresses under: one nobody can have (RFC 2606), so a sample never leads
/// anywhere.
pub const APPS_DOMAIN: &str = "weft-demo.example";

#[cfg(test)]
mod tests {
    use super::*;
    use crate::effect::Effect;
    use crate::secrets::handed_out_by;
    use crate::{Method, OPERATIONS};

    #[test]
    fn answers_only_reads_that_hand_out_no_secret() {
        let known = |id: &str| OPERATIONS.iter().any(|op| op.id == id);
        assert!(ANSWERS.iter().all(|id| known(id)), "a name in `ANSWERS` is no operation");
        for op in OPERATIONS.iter().filter(|op| answers(op)) {
            assert_eq!(op.method, Method::Get, "{} is no read", op.id);
            // A sample may hold what somebody outside the team wrote, such as a commit's message.
            let effect = Effect { strangers: false, ..op.effect };
            assert_eq!(effect, Effect::READS, "{} does more than read", op.id);
            assert!(handed_out_by(op.id).is_none(), "{} hands out a secret", op.id);
        }
    }
}
