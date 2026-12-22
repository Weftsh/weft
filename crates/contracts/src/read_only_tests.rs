use super::*;
use crate::effect::Does;
use crate::secrets::handed_out_by;
use crate::{Guard, Method, OPERATIONS};

/// The reads a client that only reads is refused, and why. A new operation that reads fails the test below until it is
/// here or in `READS`.
const LEFT_OUT: &[(&str, &str)] = &[
    ("abuse.list", "the operator's"),
    ("access.show", "who may open an app, by name"),
    ("activity.list", "the whole team's, people's names and all"),
    ("agents.rollout", "the operator's"),
    ("alerts.list", "the whole team's"),
    ("alerts.settings.get", "people's addresses"),
    ("app_key.get", "says how the key production holds stands"),
    ("billing.show", "the whole team's, and what it pays"),
    ("blobs.list", "an app's own files"),
    ("blobs.url", "an app's own files"),
    ("bypass.list", "what opens a protected preview"),
    ("clouds.list", "the whole team's"),
    ("clouds.sizes", "asks a cloud with the team's token"),
    ("domains.list", "holds the records that prove a domain is the team's"),
    ("edge.show", "the whole team's servers"),
    ("env.list", "the names of a project's variables"),
    ("env.pull", "a project's variables"),
    ("firewall.show", "whose addresses a project refuses"),
    ("github.repositories", "the whole team's private repositories"),
    ("jobs.list", "says what an app queued for itself"),
    ("logs.whole", "hands out a link that works for whoever holds it; `logs.get` reads them"),
    ("marketplace.backups", "the whole team's"),
    ("marketplace.catalog", "nothing to do with an app that runs"),
    ("marketplace.list", "the whole team's"),
    ("marketplace.show", "the whole team's"),
    ("members.list", "people's names"),
    ("metrics.full", "hands out a link that works for whoever holds it; `metrics.get` reads them"),
    ("networks.list", "the whole team's"),
    ("networks.show", "the whole team's"),
    ("referrals.show", "a person's own"),
    ("runs.get", "what a command somebody ran by hand printed"),
    ("secret_key.status", "the operator's"),
    ("servers.diagnose", "the whole team's servers"),
    ("servers.install_script", "holds the key that enrols a server"),
    ("servers.list", "the whole team's servers"),
    ("share_links.list", "what opens a protected preview"),
    ("storage.policy", "the whole team's bucket"),
    ("storage.show", "the whole team's bucket"),
    ("tokens.list", "the whole team's tokens"),
    ("webhooks.deliveries", "the whole team's"),
    ("webhooks.list", "the whole team's"),
    ("webhooks.show", "the whole team's"),
];

/// Default-deny is only as good as somebody deciding: every read in the contract is let through or left out by name.
#[test]
fn every_read_in_the_contract_is_let_through_or_left_out_by_name() {
    for op in OPERATIONS.iter().filter(|op| op.method == Method::Get) {
        let out = LEFT_OUT.iter().any(|(id, why)| *id == op.id && !why.is_empty());
        assert!(reads(op) != out, "{} reads: name it in `READS`, or in `LEFT_OUT` with why", op.id);
    }
    let known = |id: &str| OPERATIONS.iter().any(|op| op.id == id);
    assert!(READS.iter().all(|id| known(id)), "a name in `READS` is no operation");
    assert!(LEFT_OUT.iter().all(|(id, _)| known(id)), "a name in `LEFT_OUT` is no operation");
}

/// What it may call changes nothing, hands out no secret, and is about one project or lists them: the two shapes the
/// check in front of every route knows how to hold to the projects a person chose.
#[test]
fn what_it_may_call_only_reads_and_is_held_to_a_project() {
    for op in OPERATIONS.iter().filter(|op| reads(op)) {
        assert_eq!((op.method, op.effect.does), (Method::Get, Does::Reads), "{} does more than read", op.id);
        assert!(handed_out_by(op.id).is_none(), "{} hands out a secret", op.id);
        let of_a_project = op.guard == Guard::Read && op.in_path("name");
        let lists_them = op.id == "projects.list";
        assert!(of_a_project || lists_them || op.guard == Guard::Anyone, "{} is about more", op.id);
    }
}
