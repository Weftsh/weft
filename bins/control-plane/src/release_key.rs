//! Weft's release key, as this control plane was built with it (`WEFT_RELEASE_PUBLIC_KEY` at compile time, as the
//! Release workflow builds every binary and as each agent is built with it): every install script the control plane
//! writes checks the release it downloads against it (decision 0189). Never read at run time, so no setting, file or
//! release host can hand a server a key of its own.

/// The raw Ed25519 public key in hexadecimal, or none for a build without it (a build from source).
pub(crate) fn release_key() -> Option<&'static str> {
    option_env!("WEFT_RELEASE_PUBLIC_KEY").map(str::trim).filter(|key| !key.is_empty())
}
