//! Who somebody in the demo is: nobody by name, in a team that says it is the demo.

use weft_contracts::{WhoAmI, demo};
use weft_domain::TeamId;

/// It neither bills nor mails, whatever its control plane does, so no page of a plan or of alerts is offered. Its apps'
/// domain is its own, never the control plane's.
pub(super) fn sample() -> WhoAmI {
    WhoAmI {
        login: None,
        operator: false,
        team: Some(TeamId::demo().to_string()),
        analytics_id: None,
        agent: None,
        bills: false,
        mails: false,
        apps_domain: Some(demo::APPS_DOMAIN.to_owned()),
        demo: Some(demo::SAID.to_owned()),
    }
}
