//! `callers.txt` read: each row an operation, who may ask for it, what the first of them is answered and what whoever
//! asks after them is, what a member of the other team is answered, and what the request says.

use axum::http::StatusCode;
use serde_json::{Value, json};
use weft_contracts::{OPERATIONS, Operation};

/// Everyone who may ask, from whoever reaches least.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
pub(super) enum Who {
    /// No token at all.
    Nobody,
    /// The token the servers share, which is for their own API.
    AServer,
    /// The token of someone since taken off the team.
    RemovedMember,
    /// That person's browser, still signed in.
    RemovedMembersBrowser,
    /// A member of the other team.
    OtherTeam,
    /// The key an app is given, shop's preview's.
    PreviewApp,
    /// Shop's production's.
    App,
    /// The token of an MCP client a member let read blog alone.
    ReaderOfBlog,
    /// One let read every project.
    Reader,
    /// An agent's token that reaches blog, the team's other project, and its production.
    AgentOfBlog,
    /// An agent's token that reaches shop's previews.
    PreviewsAgent,
    /// One that reaches shop's production too.
    ProductionAgent,
    MembersBrowser,
    Member,
    Operator,
}

impl Who {
    pub(super) const ALL: [Self; 15] = [
        Self::Nobody,
        Self::AServer,
        Self::RemovedMember,
        Self::RemovedMembersBrowser,
        Self::OtherTeam,
        Self::PreviewApp,
        Self::App,
        Self::ReaderOfBlog,
        Self::Reader,
        Self::AgentOfBlog,
        Self::PreviewsAgent,
        Self::ProductionAgent,
        Self::MembersBrowser,
        Self::Member,
        Self::Operator,
    ];
}

/// Who may ask, in the table's words. Whoever is left out is refused: with a 401 when they are nobody the control
/// plane knows, else with a 403. What the other team's member is answered has a column of its own.
fn may(words: &str) -> Vec<Who> {
    if let Some(words) = words.strip_suffix(", a reader") {
        return [vec![Who::Reader], may(words)].concat();
    }
    if let Some(words) = words.strip_suffix(", readers") {
        return [vec![Who::ReaderOfBlog, Who::Reader], may(words)].concat();
    }
    let from = |least: Who| Who::ALL.into_iter().filter(|who| *who >= least).collect::<Vec<_>>();
    let but_a_browser = |who: Vec<Who>| who.into_iter().filter(|who| *who != Who::MembersBrowser).collect();
    match words {
        "anyone" => from(Who::ReaderOfBlog),
        "the app" => [vec![Who::App], from(Who::ProductionAgent)].concat(),
        "previews" => from(Who::PreviewsAgent),
        "previews, no browser" => but_a_browser(from(Who::PreviewsAgent)),
        "production" => from(Who::ProductionAgent),
        "blog's production" => [vec![Who::AgentOfBlog], from(Who::MembersBrowser)].concat(),
        "production, no browser" => but_a_browser(from(Who::ProductionAgent)),
        "people" => from(Who::MembersBrowser),
        "people, no browser" => from(Who::Member),
        "members" => vec![Who::MembersBrowser, Who::Member],
        "operator" => vec![Who::Operator],
        other => panic!("the table says `{other}` may ask: who is that?"),
    }
}

/// What a request is answered: its status, with the error code that goes with it, and, where the status alone does not
/// say whether anything was done, the field that does.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(super) struct Answer {
    status: u16,
    field: Option<(String, bool)>,
}

impl Answer {
    /// `200`, or `200 revoked=false`.
    fn read(text: &str) -> Self {
        let mut words = text.split_whitespace();
        let status = words.next().and_then(|status| status.parse().ok());
        let field = words.next().map(|said| {
            let (field, value) = said.split_once('=').unwrap_or_else(|| panic!("`{text}` is no answer"));
            (field.to_owned(), value.parse().unwrap_or_else(|_| panic!("`{text}` is no answer")))
        });
        Self { status: status.unwrap_or_else(|| panic!("`{text}` is no answer")), field }
    }

    /// Whoever may not ask.
    pub(super) fn refused_to(who: Who) -> Self {
        let status = match who {
            Who::Nobody | Who::AServer | Who::RemovedMember => 401,
            _ => 403,
        };
        Self { status, field: None }
    }

    pub(super) fn is_done(&self) -> bool {
        self.status < 300 && !matches!(self.field, Some((_, false)))
    }

    /// Whether `status` and `answer` are this, to the code.
    pub(super) fn is(&self, status: StatusCode, answer: &Value) -> bool {
        let code = match self.status {
            400 => "invalid_input",
            401 => "unauthorized",
            403 => "forbidden",
            404 => "not_found",
            409 => "conflict",
            _ => "",
        };
        let coded = self.status < 300 || answer["code"] == code;
        let said = self.field.as_ref().is_none_or(|(field, value)| answer[field] == json!(value));
        status.as_u16() == self.status && coded && said
    }
}

impl std::fmt::Display for Answer {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(f, "{}", self.status)?;
        self.field.as_ref().map_or(Ok(()), |(field, value)| write!(f, " with {field}={value}"))
    }
}

/// What a member of the other team is answered.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(super) enum Theirs {
    /// About their own team, which the answer says nothing but.
    Own(Answer),
    /// That there is no such thing, or that nothing was done.
    Nothing(Answer),
}

pub(super) struct Row {
    pub(super) op: &'static Operation,
    pub(super) may: Vec<Who>,
    /// What the first who may ask is answered: the control, that the request is a good one.
    pub(super) first: Answer,
    /// What everyone who asks the same after them is.
    pub(super) then: Answer,
    pub(super) theirs: Theirs,
    pub(super) says: Value,
}

pub(super) enum Line {
    Row(Row),
    /// Something that happens before the rows below it.
    Meanwhile(&'static str),
}

/// Every line of the table, in its order.
pub(super) fn table() -> Vec<Line> {
    let lines = include_str!("callers.txt").lines().map(str::trim);
    lines
        .filter(|line| !line.is_empty() && !line.starts_with('#'))
        .map(|line| match line.strip_prefix("...") {
            Some(happens) => Line::Meanwhile(happens.trim()),
            None => Line::Row(row(line)),
        })
        .collect()
}

pub(super) fn rows(table: &[Line]) -> impl Iterator<Item = &Row> {
    table.iter().filter_map(|line| match line {
        Line::Row(row) => Some(row),
        Line::Meanwhile(_) => None,
    })
}

fn row(line: &'static str) -> Row {
    let columns: Vec<&str> = line.splitn(5, '|').map(str::trim).collect();
    let [id, who, answers, theirs, says] = columns[..] else { panic!("not five columns: {line}") };
    let op = OPERATIONS.iter().find(|op| op.id == id);
    let (first, then) = answers.split_once(", then ").unwrap_or((answers, answers));
    Row {
        op: op.unwrap_or_else(|| panic!("the contract has no operation {id}: take its rows out")),
        may: may(who),
        first: Answer::read(first),
        then: Answer::read(then),
        theirs: match theirs.strip_prefix("own ") {
            Some(own) => Theirs::Own(Answer::read(own)),
            None => Theirs::Nothing(Answer::read(theirs)),
        },
        says: serde_json::from_str(says)
            .unwrap_or_else(|error| panic!("{id} says no JSON ({error}): {says}")),
    }
}
