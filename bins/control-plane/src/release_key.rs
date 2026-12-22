//! Weft's release key, as this control plane was built with it (`WEFT_RELEASE_PUBLIC_KEY` at compile time, as the
//! Release workflow builds every binary and as each agent is built with it): every install script the control plane
//! writes checks the release it downloads against it (decision 0189). Never read at run time, so no setting, file or
//! release host can hand a server a key of its own.

/// The raw Ed25519 public key in hexadecimal, or none for a build without it (a build from source).
pub(crate) fn release_key() -> Option<&'static str> {
    option_env!("WEFT_RELEASE_PUBLIC_KEY").map(str::trim).filter(|key| !key.is_empty())
}

/// What the control plane says of it as it starts, so that a published or hosted one built without it by mistake is
/// seen at its first start, not once a server it installed ran what it should not have.
pub fn said() -> String {
    said_of(release_key())
}

fn said_of(key: Option<&str>) -> String {
    match key {
        Some(key) => format!(
            "servers are installed only from releases signed with the release key {}... (decision 0189)",
            key.get(..16).unwrap_or(key)
        ),
        None => "WARNING: this control plane was built without a release key, so the servers it installs check no \
                 signature on the release they run as root, only sums from the place it came from. Right for a build \
                 from source; a released or hosted one is built with WEFT_RELEASE_PUBLIC_KEY set (decision 0189)"
            .to_owned(),
    }
}

#[cfg(test)]
mod tests {
    use super::said_of;

    #[test]
    fn says_at_the_start_which_release_key_it_holds_or_warns_that_it_holds_none() {
        let key = "d75a980182b10ab7d54bfed3c964073a0ee172f3daa62325af021a68f707511a";
        let held = said_of(Some(key));
        assert!(held.contains("the release key d75a980182b10ab7...") && !held.contains("WARNING"), "{held}");
        let none = said_of(None);
        assert!(none.starts_with("WARNING: ") && none.contains("WEFT_RELEASE_PUBLIC_KEY"), "{none}");
    }
}
