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
            "    #[serde(deserialize_with = \"weft_domain::cut_to::<64, _, _>\")]\n    pub source: String",
        );
    assert!(found(&after, &[("HygieneReport.server", "parsed")]).is_empty());
    let whole = [("HygieneReport.server", "parsed"), ("HygienePayload", "bounded")];
    assert!(found(BEFORE, &whole).is_empty());
}

#[test]
fn an_enum_that_carries_text_is_named_whole_and_a_reason_for_nothing_is_stale() {
    let types =
        "pub struct HygieneReport {\n    pub why: Unread,\n}\npub enum Unread {\n    Of { why: String },\n}";
    assert_eq!(found(types, &[("Gone.text", "cut")]), ["Unread", "Gone.text"]);
}

/// As `Upstreams.upstreams` is read: by a function of its own that takes text of any length.
#[test]
fn names_a_field_read_by_a_deserialiser_that_cuts_nothing() {
    let types = "pub struct HygieneReport {
    #[serde(deserialize_with = \"one_or_many\")]
    pub upstreams: BTreeMap<String, Vec<String>>,
}";
    assert_eq!(found(types, &[]), ["HygieneReport.upstreams"]);
    for cut in ["said_places", "weft_domain::cut_to::<200, _, _>"] {
        assert!(found(&types.replace("one_or_many", cut), &[]).is_empty(), "{cut}");
    }
    // A name that only holds one of theirs is another function's.
    assert_eq!(found(&types.replace("one_or_many", "uncut_to"), &[]), ["HygieneReport.upstreams"]);
}

#[test]
fn reaches_text_through_a_private_field_and_a_type_wrapped_over_lines() {
    let types = "pub struct HygieneReport {
    #[serde(flatten)]
    more: More,
}
struct More {
    pub(crate) notes: std::collections::BTreeMap<
        u32,
        Note,
    >,
}
#[derive(Debug, Deserialize)]
pub struct Note(pub String);
";
    assert_eq!(found(types, &[]), ["Note.0"]);
}
