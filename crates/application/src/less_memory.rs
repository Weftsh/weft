//! What the activity log says of an app that got less memory with its new server than it had (decision 0257): how much,
//! and why, by the server it landed on.

use weft_domain::ServerRecord;

/// Why an app that had `had` MB set aside has only `gets` on `server`; none where it has no less. An agent from before
/// memory settings holds every app to one amount; on any other server, only want of room gives less.
pub(crate) fn less_memory(had: u64, gets: u64, server: &ServerRecord) -> Option<String> {
    let why = if server.takes_memory {
        "no server has that much free. Deploy it again once one has".to_owned()
    } else {
        format!("{}'s agent is from before memory settings", server.id)
    };
    (gets < had).then(|| format!("it has {gets} MB there and not {had} MB: {why}"))
}
