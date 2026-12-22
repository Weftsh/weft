//! A list on the wire that an older control plane sent as one value.

use serde::Deserialize;

/// Reads each app's addresses as a list, or as one address.
pub(crate) fn one_or_many<'de, D: serde::Deserializer<'de>>(
    deserializer: D,
) -> Result<std::collections::BTreeMap<String, Vec<String>>, D::Error> {
    #[derive(Deserialize)]
    #[serde(untagged)]
    enum OneOrMany {
        One(String),
        Many(Vec<String>),
    }
    let read: std::collections::BTreeMap<String, OneOrMany> = Deserialize::deserialize(deserializer)?;
    Ok(read
        .into_iter()
        .map(|(key, value)| match value {
            OneOrMany::One(address) => (key, vec![address]),
            OneOrMany::Many(addresses) => (key, addresses),
        })
        .collect())
}
