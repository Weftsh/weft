//! Where the visitors of a moving app are led (decision 0071, `specs/tla/MovedCertificates.tla`): to the server it
//! leaves until the move is led (`Move::led_at`), and which certificates its new server still lacks until then.

use crate::host_tls::{HostTls, ServerTls, TlsTrouble, TlsWhy};
use crate::moves::Move;
use crate::placement::Placement;
use crate::time::Timestamp;

/// `placements` as visitors are led: the app of each move that has switched and is not led is back on the server it
/// left. One that is not on the move's target is left alone: a failover has placed it elsewhere since.
pub fn as_led(mut placements: Vec<Placement>, moves: &[Move]) -> Vec<Placement> {
    for waiting in moves.iter().filter(|m| m.waits_to_be_led()) {
        for app in placements.iter_mut().filter(|p| waiting.of(p) && p.server == waiting.to) {
            app.server = waiting.from.clone();
        }
    }
    placements
}

/// The names among `names`, an app's, that the server it leaves serves with a certificate in force at `now` and the one
/// it moves to does not, by what each says of its hosts. A name that DNS leads to other addresses is not among them: its
/// visitors come to neither server.
pub fn lacking<'a>(
    leaves: &ServerTls,
    takes: &ServerTls,
    names: impl IntoIterator<Item = &'a str>,
    now: Timestamp,
) -> Vec<&'a str> {
    let served = |name: &str| said_of(leaves, name).is_some_and(|host| host.serves(now));
    let settled =
        |name: &str| said_of(takes, name).is_some_and(|host| host.serves(now) || led_elsewhere(host));
    names.into_iter().filter(|name| served(name) && !settled(name)).collect()
}

fn said_of<'a>(tls: &'a ServerTls, name: &str) -> Option<&'a HostTls> {
    tls.iter().find(|host| host.host() == name)
}

fn led_elsewhere(host: &HostTls) -> bool {
    matches!(host.trouble(), Some(TlsTrouble { why: TlsWhy::WaitingDns { observed, .. }, .. }) if !observed.is_empty())
}

#[cfg(test)]
#[path = "moves_led_tests.rs"]
mod tests;
