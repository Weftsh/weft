//! A machine at a cloud provider, by the provider's own id for it.

use std::fmt;

/// The longest id read: providers' are numbers or UUIDs.
const LONGEST: usize = 64;

/// The provider's own id for a machine: never empty, and nothing but letters, digits, `-` and `_`, so a call about one
/// machine is about that machine. `DELETE /servers/` with no id after it is a call about something else, and its "not
/// found" read as "gone" once let Weft forget a machine that went on being billed (`specs/tla/ServerLifecycle.tla`,
/// `must-fail-byhand-forgets`).
#[derive(Debug, Clone, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct MachineId(String);

#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
#[error("`{0}` is not the id of a machine at a provider")]
pub struct MachineIdError(pub String);

impl MachineId {
    pub fn parse(text: &str) -> Result<Self, MachineIdError> {
        let id = |byte: u8| byte.is_ascii_alphanumeric() || matches!(byte, b'-' | b'_');
        if text.is_empty() || text.len() > LONGEST || !text.bytes().all(id) {
            return Err(MachineIdError(text.chars().take(LONGEST).collect()));
        }
        Ok(Self(text.to_owned()))
    }

    pub fn as_str(&self) -> &str {
        &self.0
    }
}

impl fmt::Display for MachineId {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(&self.0)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn reads_the_ids_providers_give_and_nothing_that_would_name_another_thing() {
        for id in ["48261037", "cb676a46-66fd-4dfb-b839-443f2e6c0b60", "m-srv_1"] {
            assert_eq!(MachineId::parse(id).unwrap().as_str(), id);
        }
        let long = "1".repeat(LONGEST + 1);
        for id in ["", " ", "1/actions", "../floating_ips/7", "1?force=true", "1#", "%2e%2e", long.as_str()] {
            assert!(MachineId::parse(id).is_err(), "{id:?}");
        }
    }
}
