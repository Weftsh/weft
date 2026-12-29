//! Every server of a team reads its routing table, and the router keeps it in a file. What only one server may know (a
//! service's password, a bucket's key) goes to that server by a call of its own (`AgentServices`, `AgentStorage`). So
//! no field the table reaches, in any type, is named as one that holds a secret.

use std::collections::{BTreeMap, BTreeSet};
use std::path::Path;

use super::agent_words::agent_types::Field;
use super::agent_words::types;

/// What a field that holds a secret has in its name.
const SECRETS: [&str; 6] = ["password", "secret", "variable", "credential", "access_key", "private_key"];

pub(super) fn shape(root: &Path, files: &[String]) -> Vec<String> {
    problems(&types(root, files))
}

fn problems(types: &BTreeMap<String, Vec<Field>>) -> Vec<String> {
    if !types.contains_key("RoutingTable") {
        return vec![
            "xtask/src/security/table_secrets.rs reads RoutingTable, which is no type any more".to_owned(),
        ];
    }
    let (mut problems, mut seen, mut next) = (Vec::new(), BTreeSet::new(), vec!["RoutingTable"]);
    while let Some(name) = next.pop() {
        let Some(fields) = types.get(name) else { continue };
        if !seen.insert(name) {
            continue;
        }
        for field in fields {
            next.extend(field.words());
            // An enum's variants are one field with no name: what their own are called is among its words.
            let named: Vec<&str> =
                if field.name.is_empty() { field.words().collect() } else { vec![&field.name] };
            let secret = |named: &&&str| SECRETS.iter().any(|secret| named.to_lowercase().contains(secret));
            problems.extend(named.iter().filter(secret).map(|named| {
                format!(
                    "{name}.{named} is in the routing table, which every server of a team reads: a secret goes to the \
                     one server that needs it, by a call of its own, as in crates/contracts/src/agent_services.rs"
                )
            }));
        }
    }
    problems.sort();
    problems
}

#[cfg(test)]
mod tests {
    use super::super::agent_words::agent_types::declared;
    use super::super::agent_words::by_name;
    use super::*;

    const TABLE: &str = "
pub struct RoutingTable {
    pub key: Option<String>,
    pub services: Option<crate::RoutedServices>,
}
pub struct RoutedServices {
    pub services: Vec<RoutedService>,
}
pub struct RoutedService {
    pub name: String,
}
pub struct AgentService {
    pub variables: BTreeMap<String, String>,
    pub bucket: AgentBucket,
}
pub struct AgentBucket {
    pub secret_access_key: String,
}
";

    fn found(text: &str) -> Vec<String> {
        let problems = problems(&by_name(declared(text).into_iter()));
        problems.iter().filter_map(|p| p.split(' ').next().map(str::to_owned)).collect()
    }

    #[test]
    fn finds_a_secret_however_deep_in_the_table_it_is() {
        assert!(found(TABLE).is_empty(), "one that no table reaches is no matter of its");
        let handed = TABLE.replace("Vec<RoutedService>", "Vec<AgentService>");
        assert_eq!(found(&handed), ["AgentBucket.secret_access_key", "AgentService.variables"]);
        for field in
            ["pub(crate) password: String", "#[serde(default)]\n    pub db_password: Option<Text<9>>"]
        {
            let beside = TABLE.replace("pub name: String", field);
            assert_eq!(found(&beside).len(), 1, "{field}");
        }
        let kinds = "pub enum RoutedService {\n    Linked { password: String },\n}\n";
        let kinds = TABLE.replace("pub struct RoutedService {\n    pub name: String,\n}\n", kinds);
        assert_eq!(found(&kinds), ["RoutedService.password"], "a variant's");
    }

    #[test]
    fn says_so_when_there_is_no_table_to_read() {
        assert_eq!(found("pub struct Routes {\n}\n").len(), 1);
    }
}
