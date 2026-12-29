//! What the page that lets an MCP client in says and asks (decisions 0161 and 0241): who asks and where their code goes,
//! which is said by where it goes and never by the client's own name alone, and what it may do, which the person chooses.

use std::collections::BTreeSet;

use weft_domain::oauth::{Authorization, Redirect};
use weft_domain::{ClientAccess, MOST_CHOSEN, PERSONAL_TOKEN_DAYS, Project, ProjectId, Readable};

use super::oauth::AUTHORIZE_PATH;
use super::pages::{escape, form_field, form_fields};

/// The form's own fields, beside the authorization's.
const ACCESS: &str = "access";
const PROJECT: &str = "project";
/// What `ACCESS` says: every project read, the ticked ones read, or everything the person can do.
const EVERY: &str = "read";
const SOME: &str = "some";
const FULL: &str = "full";

/// Why the page is shown again in place of letting the client in.
#[derive(Debug, Clone, Copy, PartialEq, Eq, thiserror::Error)]
pub(super) enum Unsaid {
    #[error("Choose what it may do.")]
    Access,
    #[error("It can only be let in to read: choose what.")]
    OnlyReads,
    #[error("Tick at least one project, or let it read every one.")]
    NoProject,
    #[error("Tick at most {MOST_CHOSEN} projects, or let it read every one.")]
    TooMany,
    #[error("One of those projects is gone: choose again.")]
    Gone,
}

/// What the person chose in `form`, of their team's `projects`, for a client whose code goes `to`.
pub(super) fn chosen(form: &str, projects: &[Project], to: &Redirect) -> Result<ClientAccess, Unsaid> {
    match form_field(form, ACCESS).as_deref() {
        Some(FULL) if to.takes(&ClientAccess::Full) => Ok(ClientAccess::Full),
        Some(FULL) => Err(Unsaid::OnlyReads),
        Some(EVERY) => Ok(ClientAccess::Read(Readable::Every)),
        Some(SOME) => {
            let ticked: BTreeSet<ProjectId> = form_fields(form, PROJECT)
                .map(|id| projects.iter().find(|project| project.id.as_str() == id).map(|p| p.id.clone()))
                .collect::<Option<_>>()
                .ok_or(Unsaid::Gone)?;
            let why = if ticked.is_empty() { Unsaid::NoProject } else { Unsaid::TooMany };
            Readable::these(ticked).map(ClientAccess::Read).ok_or(why)
        }
        _ => Err(Unsaid::Access),
    }
}

/// Everything the page is drawn from.
pub(super) struct Asked<'a> {
    pub(super) authorization: &'a Authorization,
    /// The authorization as its form repeats it.
    pub(super) hidden: &'a str,
    pub(super) login: &'a str,
    pub(super) projects: &'a [Project],
    /// What was missing, when the page is shown again.
    pub(super) unsaid: Option<Unsaid>,
}

impl Asked<'_> {
    pub(super) fn title(&self) -> String {
        match self.authorization.redirect.site() {
            Some(site) => format!("Let {site} in"),
            None => "Let a program in".to_owned(),
        }
    }

    pub(super) fn body(&self) -> String {
        let unsaid = self.unsaid.map(|why| format!("<p class=\"wrong\" role=\"alert\">{why}</p>"));
        format!(
            "{who}{unsaid}<form method=\"post\" action=\"{AUTHORIZE_PATH}\">{hidden}{access}\
             <p class=\"answers\"><button type=\"submit\" name=\"decision\" value=\"allow\">Allow</button> \
             <button type=\"submit\" name=\"decision\" value=\"deny\" class=\"quiet\">Deny</button></p></form>",
            who = self.who(),
            unsaid = unsaid.unwrap_or_default(),
            hidden = self.hidden,
            access = self.access(),
        )
    }

    /// Who asks. A client's name is its own claim, so it is quoted, and stands beside where the code goes.
    fn who(&self) -> String {
        let name = escape(&self.authorization.client.name);
        let login = escape(self.login);
        let place = escape(&self.authorization.redirect.place());
        match self.authorization.redirect.site() {
            Some(_) => format!(
                "<p><strong>{place}</strong> asks to reach your team on this Weft control plane, signed in as \
                 <strong>{login}</strong>. It calls itself \u{201c}{name}\u{201d}.</p>\
                 <p>{place} keeps the token it gets, which works for {PERSONAL_TOKEN_DAYS} days or until you revoke \
                 it. Allow this only if you have just started connecting Weft there yourself.</p>"
            ),
            None => format!(
                "<p>A program on your computer, calling itself <strong>{name}</strong>, asks to be let in to this \
                 Weft control plane as <strong>{login}</strong>, with a token of its own that works for \
                 {PERSONAL_TOKEN_DAYS} days while you are a member of this team.</p>\
                 <p>Your browser will hand it over at <code>{place}</code>. Allow it only if you have just started \
                 signing it in.</p>"
            ),
        }
    }

    /// What it may do: reading alone is chosen already for a client that keeps its token elsewhere or asked for no more, and
    /// everything is no choice for one that can only be let in to read.
    fn access(&self) -> String {
        let reads = self.authorization.reads_unless_said();
        let choice = |value: &str, chosen: bool, name: &str, what: &str| {
            let checked = if chosen { " checked" } else { "" };
            format!(
                "<label><input type=\"radio\" name=\"{ACCESS}\" value=\"{value}\" required{checked}>\
                 <span><strong>{name}</strong>{what}</span></label>"
            )
        };
        let every = choice(
            EVERY,
            reads,
            "Read every project",
            "Deployments, build logs, logs and metrics. It can change nothing, and is never shown a variable.",
        );
        let some = if self.projects.is_empty() {
            String::new()
        } else {
            let boxes: String = self.projects.iter().map(tick).collect();
            let some = choice(SOME, false, "Read only the projects you choose", "The same, for those alone.");
            format!("<div class=\"some\">{some}<ul>{boxes}</ul></div>")
        };
        let all = if self.authorization.redirect.takes(&ClientAccess::Full) {
            let what = "Deploy, change and delete, and read variables, on everything your team has here. GitHub asks you to \
                        confirm.";
            choice(FULL, !reads, "Do everything you can", what)
        } else {
            String::new()
        };
        format!("<fieldset><legend>What may it do?</legend>{every}{some}{all}</fieldset>")
    }
}

fn tick(project: &Project) -> String {
    format!(
        "<li><label><input type=\"checkbox\" name=\"{PROJECT}\" value=\"{}\"><span>{}</span></label></li>",
        escape(project.id.as_str()),
        escape(project.name.as_str()),
    )
}
