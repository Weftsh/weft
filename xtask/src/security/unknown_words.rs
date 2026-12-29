//! The control plane, the agent and the router move to a release at different times, so each reads what a newer one
//! sent. serde refuses a whole message for one word of an enum it does not know: a routing table with one new
//! environment in one route would leave its server on the table before it, for every app on it. So every enum those
//! messages reach says what it is for a word it does not know (`#[serde(other)]`), or is named here with what one such
//! word costs.

use std::collections::{BTreeMap, BTreeSet};
use std::path::Path;

use super::agent_words::agent_types::Field;
use super::agent_words::types;

/// What the programs send each other that one refused word would lose whole.
const MESSAGES: [&str; 8] = [
    "RoutingTable",
    "Claimed",
    "AgentHello",
    "Report",
    "Upstreams",
    "RouterLoad",
    "AgentServices",
    "ServicesReport",
];

/// The enums that refuse a word they do not know, and what that costs.
const REFUSED: &[(&str, &str)] = &[
    ("CronTask", "in a build's report alone: that job's report is refused, and no other's"),
    ("ManagerTool", "in one job and its report: that job is handed out again until its tries run out"),
    ("Site", "in a build's report alone: that job's report is refused, and no other's"),
    ("SiteProgram", "in one job and its report: that job is handed out again until its tries run out"),
];

pub(super) fn shape(root: &Path, files: &[String]) -> Vec<String> {
    problems(&types(root, files), REFUSED)
}

fn problems(types: &BTreeMap<String, Vec<Field>>, refused: &[(&str, &str)]) -> Vec<String> {
    let gone = MESSAGES.iter().filter(|name| !types.contains_key(**name));
    let mut problems: Vec<String> = gone
        .map(|name| format!("xtask/src/security/unknown_words.rs reads {name}, which is no message any more"))
        .collect();
    let mut seen = BTreeSet::new();
    let mut next: Vec<&str> = MESSAGES.to_vec();
    while let Some(name) = next.pop() {
        let Some((name, fields)) = types.get_key_value(name) else { continue };
        if seen.insert(name.as_str()) {
            next.extend(fields.iter().filter(|field| field.is_read()).flat_map(Field::words));
        }
    }
    let refuses = |name: &&&str| types.get(**name).is_some_and(|of| of.iter().any(Field::refuses_a_new_word));
    let found: BTreeSet<&str> = seen.iter().filter(refuses).copied().collect();
    problems.extend(found.iter().filter(|name| !refused.iter().any(|(known, _)| known == *name)).map(|name| {
        format!(
            "{name} travels between programs of different releases, and one word of it that a release does not know \
             refuses the whole message: give it an `Unknown` variant with `#[serde(other)]` and say what each reader \
             does with it, or name it in xtask/src/security/unknown_words.rs with what one such word costs"
        )
    }));
    problems.extend(refused.iter().filter(|(known, _)| !found.contains(known)).map(|(known, _)| {
        format!("{known} refuses no message any more: take it out of xtask/src/security/unknown_words.rs")
    }));
    problems
}

#[cfg(test)]
mod tests {
    use super::super::agent_words::agent_types::declared;
    use super::super::agent_words::by_name;
    use super::*;

    /// The routing table's types as they were when one new environment refused the table.
    const BEFORE: &str = "
pub struct RoutingTable {
    pub routes: Vec<HostRoute>,
}
pub struct HostRoute {
    pub environment: RouteEnvironment,
    pub moving: Option<crate::RouteMove>,
}
pub enum RouteEnvironment {
    Production,
    Preview,
}
pub enum RouteMove {
    Arriving { id: String },
    #[serde(other)]
    Unknown,
}
pub enum NeverSent {
    One,
}
pub struct Claimed {
}
pub struct AgentHello {
}
pub struct Report {
}
pub struct Upstreams {
}
pub struct RouterLoad {
}
pub struct AgentServices {
}
pub struct ServicesReport {
}
";

    fn found(text: &str, refused: &[(&str, &str)]) -> Vec<String> {
        let types = by_name(declared(text).into_iter());
        problems(&types, refused).iter().filter_map(|p| p.split(' ').next().map(str::to_owned)).collect()
    }

    #[test]
    fn finds_an_enum_whose_new_word_would_refuse_a_whole_message() {
        assert_eq!(found(BEFORE, &[]), ["RouteEnvironment"]);
        let after = BEFORE.replace("    Preview,\n", "    Preview,\n    #[serde(other)]\n    Unknown,\n");
        assert!(found(&after, &[]).is_empty());
    }

    #[test]
    fn takes_the_attribute_itself_and_no_comment_string_or_layout_for_it() {
        let odd = "/// An \" and a } nobody closes, '\"' beside b'\"', and /* #[serde(other)]\n#[derive(Debug, Clone)]\n\
                   pub enum RouteEnvironment {\n    // }\n    /// pub enum Unread {\n    #[serde(rename = \"other }\")]\n    \
                   Production,\n\n    Preview { letter: char },\n}\n";
        let before = BEFORE.replace("pub enum RouteEnvironment {\n    Production,\n    Preview,\n}\n", odd);
        assert_ne!(before, BEFORE);
        assert_eq!(found(&before, &[]), ["RouteEnvironment"]);
        for said in
            ["// #[serde(other)]\n    Production,", "/* #[serde(other)] */ Production, // #[serde(other)]"]
        {
            let said = before.replace("Production,", said);
            assert_eq!(found(&said, &[]), ["RouteEnvironment"], "a comment answers for nothing");
        }
        for unknown in ["#[serde(other)]\n    Unknown,\n", "#[serde(\n        other,\n    )] Unknown,\n"] {
            let after = before.replace("letter: char },\n", &format!("letter: char }},\n    {unknown}"));
            assert!(found(&after, &[]).is_empty(), "{unknown}");
        }
    }

    #[test]
    fn passes_one_named_with_what_it_costs_and_finds_a_name_that_refuses_nothing() {
        assert!(found(BEFORE, &[("RouteEnvironment", "a route")]).is_empty());
        assert_eq!(found(BEFORE, &[("RouteEnvironment", "a route"), ("RouteMove", "a move")]), ["RouteMove"]);
    }
}
