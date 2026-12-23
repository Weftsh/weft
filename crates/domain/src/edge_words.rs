//! What the activity log says of a team's edge (decision 0086): that it is on or off, who took the address and why, and
//! that the provider did not route it.

use core::net::IpAddr;

use super::{EdgeRecord, Unfit};
use crate::ids::ServerId;

/// The activity log's words for edge mode turned on at `address`.
pub fn turned_on(address: IpAddr, holder: &ServerId, standby: Option<&ServerId>) -> (String, String) {
    (
        format!("edge mode is on: every app answers at {address}, held by {holder}"),
        standby.map_or_else(
            || "nothing stands by yet".to_owned(),
            |standby| format!("{standby} stands by to take it"),
        ),
    )
}

/// The activity log's words for a pass that changed the holder or the standby, from `before` to the new pair, with
/// why each server left (`unfit`, by server). None when nothing changed.
pub fn changed(
    before: &EdgeRecord,
    holder: Option<&ServerId>,
    standby: Option<&ServerId>,
    unfit: &dyn Fn(&ServerId) -> Option<Unfit>,
) -> Option<(String, String)> {
    let address = before.address;
    let left = |server: &ServerId| {
        unfit(server).map_or_else(|| format!("{server} left the edge"), |u| u.why(server))
    };
    if before.holder.as_ref() != holder {
        let what = match (holder, before.holder.as_ref()) {
            (Some(new), Some(old)) => {
                format!("{new} took the edge address {address} from {old}: {}", left(old))
            }
            (Some(new), None) => format!("{new} took the edge address {address}"),
            (None, Some(old)) => format!("no server can take the edge address {address}: {}", left(old)),
            (None, None) => return None,
        };
        let why = match (holder, standby) {
            (None, _) => "each name points at its own server until one can".to_owned(),
            (Some(_), None) => "nothing stands by".to_owned(),
            (Some(_), Some(s)) => format!("{s} stands by"),
        };
        return Some((what, why));
    }
    if before.standby.as_ref() == standby {
        return None;
    }
    let why = before.standby.as_ref().map_or_else(|| "nothing stood by".to_owned(), left);
    let what = standby.map_or_else(
        || format!("nothing stands by for the edge address {address}"),
        |s| format!("{s} stands by for the edge address {address}"),
    );
    Some((what, why))
}

/// The activity log's words for a provider that answered that it does not route the address to the server that holds it.
/// `what` is the same each time it says so, whatever `error` does.
pub fn not_routed(edge: &EdgeRecord, holder: &ServerId, error: &dyn std::fmt::Display) -> (String, String) {
    let (kind, address) = (edge.cloud.as_str(), edge.address);
    (
        format!("{kind} refuses to route the edge address {address} to {holder}"),
        format!(
            "{error}. Every app's name points at that address: put it right in {kind}, or turn edge mode off with \
             `weft edge disable`, and each app answers at its own server's address"
        ),
    )
}

/// The activity log's words for edge mode turned off.
pub fn turned_off(address: IpAddr) -> (String, String) {
    (
        format!("edge mode is off: {address} is given back"),
        "each app answers at its own server's address again".to_owned(),
    )
}
