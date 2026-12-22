//! What an agent sends is kept and shown to everyone who reads its server, and a server is the customer's own: whoever
//! has its key writes what they like in a report. So every text field of every body an agent posts is held to a length
//! as it is read from the wire (`weft_domain::OneLine<N>`, whose `Deserialize` cuts, or a `deserialize_with` known to
//! cut), or is named here with what holds it before it is kept. A server's hygiene (decision 0212) once kept a
//! version, a source and a note of any length, a control character in them too.

use std::collections::{BTreeMap, BTreeSet};
use std::path::Path;

#[path = "agent_types.rs"]
pub(super) mod agent_types;
use agent_types::{Field, declared};

/// The text fields taken from an agent as they come, and what holds each before it is kept or shown. A type named
/// whole is cut by the function its reason names.
const HELD: &[(&str, &str)] = &[
    ("AgentHello.server", "parsed as a server's id"),
    ("AgentHello.routes", "compared with the table's own ETag, never kept"),
    ("AppDiskWrites.project", "one of the team's own projects, or left out"),
    ("AppDiskWrites.revision", "one of the project's own deployments, or left out"),
    ("AgentLogLine.project", "one of the team's own projects, or left out"),
    ("AgentLogLine.text", "cut to `MAX_LINE_LEN` (`Logs::record`)"),
    ("AgentMinute.project", "one of the team's own projects, or left out"),
    ("AgentMinute.revision", "one of the project's own deployments, or left out"),
    ("AppsReport.server", "parsed as a server's id"),
    ("ChallengeValue.server", "parsed as a server's id"),
    ("ChallengeValue.name", "only the name the server's own wildcard is proved at"),
    ("ChallengeValue.value", "only what an ACME challenge's value looks like"),
    ("DeliveryClaim.server", "parsed as a server's id"),
    ("DeliveryReport.server", "parsed as a server's id"),
    ("DeliveryReport.why", "cut to `LONGEST_WHY` (`http/deliveries.rs`)"),
    ("DiskReport.server", "parsed as a server's id"),
    ("HygienePayload.unattended_upgrades", "parsed as one of three words"),
    ("HygieneReport.server", "parsed as a server's id"),
    ("LogBatch.server", "parsed as a server's id"),
    ("MetricBatch.server", "parsed as a server's id"),
    ("MissingBuild.project", "one of the team's own projects, or passed over"),
    ("MissingBuild.revision", "parsed as a revision's id"),
    ("MoveReport.id", "looked up among the team's own moves"),
    ("Report.server", "parsed as a server's id"),
    ("Report.warnings", "at most `MAX_WARNINGS`, each cut (`http/agent.rs`)"),
    ("Report.commit", "a commit's id, or refused (`check_commit`)"),
    ("Report.commit_message", "cut as a commit's note is (`CommitNote`)"),
    ("Report.skipped", "cut (`http/agent.rs`)"),
    ("ReportedApp.project", "one of the team's own projects, or left out"),
    ("ReportedApp.revision", "one of the project's own deployments, or left out"),
    ("ReportedApp.state", "parsed as one of an app's states"),
    ("Running", "`Running::bounded`"),
    ("SmokeReport.server", "parsed as a server's id"),
    ("SmokeReport.project", "one of the team's own projects, or refused"),
    ("SmokeReport.revision", "parsed as a revision's id"),
    ("SmokeTest", "`SmokeTest::bounded`"),
    ("TlsHostStatus", "`ServerTls::held`, which every list of them becomes"),
];

/// Where the bodies' types are, the wire's own first: a name in both is the wire's.
const TYPES: [&str; 2] = ["crates/contracts/src/", "crates/domain/src/"];
const HANDLERS: &str = "bins/control-plane/src/http/";

pub(super) fn shape(root: &Path, files: &[String]) -> Vec<String> {
    let bodies: BTreeSet<String> = read(root, files, HANDLERS).iter().flat_map(|text| bodies(text)).collect();
    if bodies.is_empty() {
        return vec![format!(
            "no agent route's body was found in {HANDLERS}: xtask/src/security/agent_words.rs looks for \
             `Extension<AgentCaller>` beside `Json<..>` in a handler's arguments, so teach it what they look like now"
        )];
    }
    problems(bodies, &types(root, files), HELD)
}

/// The fields of every type the programs send each other, by its name.
pub(super) fn types(root: &Path, files: &[String]) -> BTreeMap<String, Vec<Field>> {
    let mut types = BTreeMap::new();
    for under in TYPES {
        for (name, fields) in by_name(read(root, files, under).iter().flat_map(|text| declared(text))) {
            types.entry(name).or_insert(fields);
        }
    }
    types
}

/// The Rust files under `under`, but for tests.
fn read(root: &Path, files: &[String], under: &str) -> Vec<String> {
    files
        .iter()
        .filter(|f| f.starts_with(under) && f.ends_with(".rs") && !f.ends_with("tests.rs"))
        .filter_map(|f| std::fs::read_to_string(root.join(f)).ok())
        .collect()
}

/// The type each handler that an agent calls reads its body as.
fn bodies(text: &str) -> Vec<String> {
    text.split("\nfn ")
        .flat_map(|part| part.split(" fn "))
        .filter_map(|function| function.split_once(") -> ").map(|(arguments, _)| arguments))
        .filter(|arguments| arguments.contains("Extension<AgentCaller>"))
        .filter_map(|arguments| {
            let (_, after) = arguments.split_once("Json<")?;
            let name = after.split('>').next()?;
            Some(name.rsplit("::").next().unwrap_or(name).to_owned())
        })
        .collect()
}

/// The fields of each type, by its name: of all that share one, since two modules may each keep a type to themselves.
pub(super) fn by_name(declared: impl Iterator<Item = (String, Vec<Field>)>) -> BTreeMap<String, Vec<Field>> {
    let mut types: BTreeMap<String, Vec<Field>> = BTreeMap::new();
    for (name, fields) in declared {
        types.entry(name).or_default().extend(fields);
    }
    types
}

/// Every text field reached from `bodies` that nothing holds to a length, and every reason in `held` for a field that
/// is no longer reached.
fn problems(
    bodies: BTreeSet<String>,
    types: &BTreeMap<String, Vec<Field>>,
    held: &[(&str, &str)],
) -> Vec<String> {
    let mut problems = Vec::new();
    let mut used = BTreeSet::new();
    let mut seen = BTreeSet::new();
    let mut next: Vec<String> = bodies.into_iter().collect();
    while let Some(name) = next.pop() {
        let Some(fields) = types.get(&name) else { continue };
        if !seen.insert(name.clone()) {
            continue;
        }
        if held.iter().any(|(whole, _)| *whole == name) {
            used.insert(name);
            continue;
        }
        for field in fields.iter().filter(|field| field.is_read()) {
            next.extend(field.words().filter(|word| types.contains_key(*word)).map(str::to_owned));
            if field.is_cut() || !field.words().any(|word| matches!(word, "String" | "Value")) {
                continue;
            }
            let at = if field.name.is_empty() { name.clone() } else { format!("{name}.{}", field.name) };
            if held.iter().any(|(known, _)| *known == at) {
                used.insert(at);
            } else {
                problems.push(format!(
                    "{at} is text an agent sends, of any length and any characters: read it as a \
                     `weft_domain::OneLine<N>`, or name it in xtask/src/security/agent_words.rs with what holds it \
                     before it is kept or shown"
                ));
            }
        }
    }
    problems.sort();
    problems.extend(held.iter().filter(|(known, _)| !used.contains(*known)).map(|(known, _)| {
        format!(
            "{known} is no text an agent sends any more: take it out of xtask/src/security/agent_words.rs"
        )
    }));
    problems
}

#[cfg(test)]
#[path = "agent_words_tests.rs"]
mod tests;
