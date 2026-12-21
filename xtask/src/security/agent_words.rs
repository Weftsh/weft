//! What an agent sends is kept and shown to everyone who reads its server, and a server is the customer's own: whoever
//! has its key writes what they like in a report. So every text field of every body an agent posts is held to a length
//! as it is read from the wire (`weft_domain::OneLine<N>`, whose `Deserialize` cuts, or a `deserialize_with` that
//! does), or is named here with what holds it before it is kept. A server's hygiene (decision 0212) once kept a
//! version, a source and a note of any length, a control character in them too.

use std::collections::{BTreeMap, BTreeSet};
use std::path::Path;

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
    let read = |under: &str| -> Vec<String> {
        files
            .iter()
            .filter(|f| f.starts_with(under) && f.ends_with(".rs") && !f.ends_with("tests.rs"))
            .filter_map(|f| std::fs::read_to_string(root.join(f)).ok())
            .collect()
    };
    let bodies: BTreeSet<String> = read(HANDLERS).iter().flat_map(|text| bodies(text)).collect();
    if bodies.is_empty() {
        return vec![format!(
            "no agent route's body was found in {HANDLERS}: xtask/src/security/agent_words.rs looks for \
             `Extension<AgentCaller>` beside `Json<..>` in a handler's arguments, so teach it what they look like now"
        )];
    }
    let mut types = BTreeMap::new();
    for text in TYPES.iter().flat_map(|under| read(under)) {
        for (name, body) in declared(&text) {
            types.entry(name).or_insert(body);
        }
    }
    problems(bodies, &types, HELD)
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

/// Each struct and enum `text` declares and what is between its braces, as rustfmt lays them out, comments left out.
fn declared(text: &str) -> Vec<(String, String)> {
    let mut found = Vec::new();
    let mut lines = text.lines();
    while let Some(line) = lines.next() {
        let Some(rest) = line.strip_prefix("pub struct ").or_else(|| line.strip_prefix("pub enum ")) else {
            continue;
        };
        if !rest.ends_with('{') {
            continue;
        }
        let name: String = rest.chars().take_while(|c| c.is_alphanumeric() || *c == '_').collect();
        let body = lines.by_ref().take_while(|l| *l != "}").filter(|l| !l.trim_start().starts_with("//"));
        let is_enum = line.starts_with("pub enum ");
        let body: Vec<&str> = body.collect();
        found.push((name, format!("{}{}", if is_enum { "enum\n" } else { "" }, body.join("\n"))));
    }
    found
}

/// Each field of `body`: its name, the attributes over it, and its type. An enum is one field with no name.
fn fields(body: &str) -> Vec<(String, String, String)> {
    if let Some(variants) = body.strip_prefix("enum\n") {
        return vec![(String::new(), String::new(), variants.to_owned())];
    }
    let mut fields = Vec::new();
    let mut attributes = String::new();
    for line in body.lines() {
        if let Some((name, of)) = line.strip_prefix("    pub ").and_then(|field| field.split_once(':')) {
            fields.push((name.to_owned(), std::mem::take(&mut attributes), of.to_owned()));
        } else {
            attributes.push_str(line);
        }
    }
    fields
}

/// Every text field reached from `bodies` that nothing holds to a length, and every reason in `held` for a field that
/// is no longer reached.
fn problems(
    bodies: BTreeSet<String>,
    types: &BTreeMap<String, String>,
    held: &[(&str, &str)],
) -> Vec<String> {
    let mut problems = Vec::new();
    let mut used = BTreeSet::new();
    let mut seen = BTreeSet::new();
    let mut next: Vec<String> = bodies.into_iter().collect();
    while let Some(name) = next.pop() {
        let Some(body) = types.get(&name) else { continue };
        if !seen.insert(name.clone()) {
            continue;
        }
        if held.iter().any(|(whole, _)| *whole == name) {
            used.insert(name);
            continue;
        }
        for (field, attributes, of) in fields(body) {
            let words = || of.split(|c: char| !(c.is_alphanumeric() || c == '_'));
            next.extend(words().filter(|word| types.contains_key(*word)).map(str::to_owned));
            let at = if field.is_empty() { name.clone() } else { format!("{name}.{field}") };
            let text = words().any(|word| matches!(word, "String" | "Value"));
            if !text || attributes.contains("deserialize_with") {
                continue;
            }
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
mod tests {
    use super::*;

    const HANDLER: &str = "
/// Keeps a report.
pub(super) async fn record<S: Stores>(
    State(state): State<AppState<S>>,
    Extension(agent): Extension<AgentCaller>,
    body: Result<Json<HygieneReport>, JsonRejection>,
) -> Result<Json<serde_json::Value>, Failure> {
}
async fn create(caller: Caller, body: Result<Json<NewProject>, JsonRejection>) -> Result<Json<A>, Failure> {}
";

    /// `HygienePayload` as it was when a server's version, and a summary's source and note, were kept at any length.
    const BEFORE: &str = "
pub struct HygieneReport {
    pub server: String,
    pub hygiene: HygienePayload,
}

pub struct HygienePayload {
    pub reboot_required: bool,
    /// The version it runs, a `String`.
    #[schema(value_type = Option<String>)]
    pub agent_version: Option<String>,
    pub cve_summary: Option<CveSummaryView>,
}

pub struct CveSummaryView {
    pub source: String,
    pub findings: u32,
}

pub enum Unread {
    Of { why: String },
}
";

    fn found(types: &str, held: &[(&str, &str)]) -> Vec<String> {
        problems(bodies(HANDLER).into_iter().collect(), &declared(types).into_iter().collect(), held)
            .iter()
            .filter_map(|p| p.split_once(" is ").map(|(at, _)| at.to_owned()))
            .collect()
    }

    #[test]
    fn finds_the_bodies_agents_send_and_no_one_elses() {
        assert_eq!(bodies(HANDLER), ["HygieneReport"]);
    }

    #[test]
    fn names_every_text_field_an_agent_can_fill_through_the_types_inside() {
        let held = [("HygieneReport.server", "parsed")];
        assert_eq!(found(BEFORE, &held), ["CveSummaryView.source", "HygienePayload.agent_version"]);
    }

    #[test]
    fn passes_a_field_whose_type_or_attribute_cuts_it_and_a_type_held_whole() {
        let after =
            BEFORE.replace("agent_version: Option<String>", "agent_version: Option<OneLine<64>>").replace(
                "    pub source: String",
                "    #[serde(deserialize_with = \"cut\")]\n    pub source: String",
            );
        assert!(found(&after, &[("HygieneReport.server", "parsed")]).is_empty());
        let whole = [("HygieneReport.server", "parsed"), ("HygienePayload", "bounded")];
        assert!(found(BEFORE, &whole).is_empty());
    }

    #[test]
    fn an_enum_that_carries_text_is_named_whole_and_a_reason_for_nothing_is_stale() {
        let types = "pub struct HygieneReport {\n    pub why: Unread,\n}\npub enum Unread {\n    Of { why: String },\n}";
        assert_eq!(found(types, &[("Gone.text", "cut")]), ["Unread", "Gone.text"]);
    }
}
