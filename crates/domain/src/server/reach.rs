//! How the newest agent is put on a server, by how Weft reaches it. Every message that would say "install it again" takes
//! its words from here, as what works on one kind of server is refused on the other.

/// How Weft reaches a server to put a newer agent on it.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
pub enum ServerReach {
    /// It was connected (`weft servers connect`), so Weft can install on it.
    OverSsh,
    /// Not at all, as it has no connection. Weft made it in a cloud account, where it installed Weft as it first booted
    /// (decision 0021), or a person started its agent by hand with `WEFT_AGENT_TOKEN`: nothing kept tells the two apart
    /// here, so the words for it hold for both.
    Unconnected,
}

impl ServerReach {
    /// How a server is reached that is `connected` over SSH, or is not.
    pub const fn of(connected: bool) -> Self {
        if connected { Self::OverSsh } else { Self::Unconnected }
    }

    /// The commands that get `on`, a server's id or `<server>`, the newest agent, in the order they work in. No full
    /// stop at the end.
    pub fn newest_agent(self, on: &str) -> String {
        match self {
            // Weft gives its key up once an agent has called in (decision 0251), and installs nothing without one.
            Self::OverSsh => format!(
                "`weft servers rotate-key {on}` makes an SSH key to add there if Weft holds none, then `weft servers \
                 install {on}` puts the newest agent there"
            ),
            Self::Unconnected => format!(
                "`weft servers create <provider>` makes a new server with the newest agent, then `weft servers drain \
                 {on}` and `weft servers destroy {on}` remove the old one; if you started its agent by hand, start \
                 the newest agent there instead"
            ),
        }
    }

    /// The same where what says it cannot tell how the server is reached: each way, and which server it is for.
    pub fn newest_agent_either_way(on: &str) -> String {
        format!(
            "For a server connected over SSH, {}. For one Weft made in a cloud account, {}",
            Self::OverSsh.newest_agent(on),
            Self::Unconnected.newest_agent(on)
        )
    }
}

#[cfg(test)]
mod tests {
    use super::ServerReach;

    #[test]
    fn a_connected_server_is_installed_over_once_there_is_a_key() {
        assert_eq!(
            ServerReach::of(true).newest_agent("srv_1"),
            "`weft servers rotate-key srv_1` makes an SSH key to add there if Weft holds none, then `weft servers \
             install srv_1` puts the newest agent there"
        );
    }

    #[test]
    fn any_other_is_replaced_or_started_again_by_hand_and_never_installed_over() {
        let said = ServerReach::of(false).newest_agent("srv_1");
        assert_eq!(
            said,
            "`weft servers create <provider>` makes a new server with the newest agent, then `weft servers drain \
             srv_1` and `weft servers destroy srv_1` remove the old one; if you started its agent by hand, start the \
             newest agent there instead"
        );
        assert!(!said.contains("servers install") && !said.contains("rotate-key"), "{said}");
    }

    #[test]
    fn where_it_cannot_be_told_each_way_says_which_server_it_is_for() {
        let said = ServerReach::newest_agent_either_way("<server>");
        let at = |words: &str| said.find(words).unwrap_or_else(|| panic!("no {words:?} in: {said}"));
        assert!(at("connected over SSH") < at("rotate-key <server>"), "{said}");
        assert!(at("install <server>") < at("one Weft made in a cloud account"), "{said}");
        assert!(at("one Weft made in a cloud account") < at("servers create <provider>"), "{said}");
    }
}
