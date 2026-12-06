//! The script that puts a team's edge address on a server (decision 0086), which the install puts at
//! `/usr/local/lib/weft/edge-addresses` and `weft-edge.service` runs as root, at boot and whenever the agent changes
//! `/var/lib/weft/edge/addresses` (`weft-edge.path` watches its folder). The agent is not root and cannot add an
//! address itself. The script adds each IPv4 address listed there to the interface of the default route as a /32,
//! labelled as Weft's (`<interface>:weft`), and removes each address with that label the file no longer lists: no
//! other address of the server is touched. A missing file lists nothing, which is how `weft-uninstall` takes them all
//! off. With no default route it adds nothing and says so; a label the interface's name leaves no room for is refused.

pub(crate) const EDGE_ADDRESSES: &str = r#"#!/bin/sh
# Run as root by weft-edge.service (decision 0086), at boot and whenever Weft's agent changes the addresses this server
# holds for its team's edge: adds each IPv4 address the file lists to the interface of the default route as a /32,
# labelled as Weft's, and removes each address with that label the file no longer lists. Nothing else.
set -u
list="${1:-/var/lib/weft/edge/addresses}"
dev="$(ip -4 route show default | sed -n 's/.* dev \([^ ]*\).*/\1/p' | head -n 1)"
if [ -z "$dev" ]; then echo "this server has no default route: no edge address is added" >&2; exit 0; fi
label="$dev:weft"
if [ "${#label}" -gt 15 ]; then echo "$dev's name leaves no room for the label $label: no edge address is added" >&2; exit 1; fi
wanted=""
[ -f "$list" ] && wanted="$(grep -E '^[0-9]{1,3}(\.[0-9]{1,3}){3}$' "$list")"
held="$(ip -4 -o addr show dev "$dev" label "$label" | sed -n 's/.* inet \([0-9.]*\)\/32 .*/\1/p')"
status=0
for address in $held; do
  printf '%s\n' "$wanted" | grep -qxF "$address" && continue
  ip addr del "$address/32" dev "$dev" && echo "took $address off $dev" || status=1
done
for address in $wanted; do
  printf '%s\n' "$held" | grep -qxF "$address" && continue
  ip addr add "$address/32" dev "$dev" label "$label" && echo "added $address to $dev" || status=1
done
exit "$status"
"#;

#[cfg(test)]
#[path = "edge_addresses_tests.rs"]
mod tests;
