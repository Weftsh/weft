//! What a deploy that waits for memory says, in words: that its app moves first, or why it stays and what helps, by what
//! `ShortOfMemory` decided; or that it is too large for any server Weft would add.

use core::fmt;

use crate::abuse::Takedown;
use crate::autoscale_words::listed;
use crate::ids::ServerId;
use crate::memory_moves::{MemoryMove, PassedBy, Stays};
use crate::moves::MoveCause;
use crate::{EnvTarget, ProjectSlug};

/// An app whose server has too little for what its next deploy needs.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ShortWhereItRuns {
    pub app: ProjectSlug,
    pub environment: EnvTarget,
    pub need_mb: u64,
    pub server: ServerId,
    /// What the app could have there, counting what it has.
    pub room_mb: u64,
}

/// The megabytes for apps on a server that Weft would make in the team's cloud account now, and how that is known.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum NewServerMemory {
    /// One of its size reported it.
    Reported(u64),
    /// It is a little less than the provider lists for its size.
    Listed(u64),
}

impl NewServerMemory {
    #[must_use]
    pub const fn megabytes(self) -> u64 {
        match self {
            Self::Reported(mb) | Self::Listed(mb) => mb,
        }
    }

    /// That the servers Weft makes "have 3900 MB", or about so much.
    #[must_use]
    pub fn have(self) -> String {
        match self {
            Self::Reported(mb) => format!("have {mb} MB"),
            Self::Listed(mb) => format!("have about {mb} MB"),
        }
    }

    /// What a deploy of `app` says that would have `need_mb` on such a server, where that is more than the server has.
    #[must_use]
    pub fn too_little_for(self, app: &ProjectSlug, environment: EnvTarget, need_mb: u64) -> Option<String> {
        let have = self.have();
        (need_mb > self.megabytes()).then(|| {
            format!(
                "{}, and the servers Weft makes in this account {have}: lower {} memory, or pick a larger size",
                needs(app, environment, need_mb),
                words(environment).their
            )
        })
    }
}

/// Of the app alone, whatever becomes of it.
impl fmt::Display for ShortWhereItRuns {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "{}: lower {} memory, or make room there", self.short(), self.words().their)
    }
}

/// How a sentence speaks of a production, or of previews.
struct Words {
    they: &'static str,
    them: &'static str,
    their: &'static str,
    are: &'static str,
    have: &'static str,
    /// What the ending of a verb is.
    s: &'static str,
}

impl ShortWhereItRuns {
    /// What a deploy of it says now that `decided` is what becomes of the app, whose project is `down` where it is taken
    /// down, and a server that Weft would add for it has what `new` says, where that is known. How large that one is says
    /// nothing where a server they have holds the app once its agent is updated.
    pub fn said(
        &self,
        decided: &MemoryMove,
        down: Option<&Takedown>,
        new: Option<NewServerMemory>,
    ) -> String {
        let Words { they, s, .. } = self.words();
        match decided {
            MemoryMove::To { server, .. } => format!("{}: {they} move{s} to {server} first", self.short()),
            MemoryMove::Stays { why, memory_mb, once_over } => {
                // That it moves once a move is over would not come true.
                let why = once_over.as_ref().unwrap_or(why);
                new.filter(|_| why.for_want_of_a_server() && !matches!(why, Stays::OlderAgents(_)))
                    .and_then(|new| new.too_little_for(&self.app, self.environment, *memory_mb))
                    .unwrap_or_else(|| self.stays(why, down))
            }
        }
    }

    fn stays(&self, why: &Stays, down: Option<&Takedown>) -> String {
        let Self { server, need_mb, .. } = self;
        let (app, needs, short, no_room) = (self.named(), self.needs(), self.short(), self.no_room());
        let Words { they, them, their, are, have, s } = self.words();
        let lower = format!("lower {their} memory");
        let connect = format!("{lower}, or connect a server");
        let make_room = format!("{lower}, or make room on {server}");
        match why {
            Stays::TakenDown => down.map_or_else(|| self.to_string(), |down| down.refusal(self.app.as_str())),
            Stays::BuildUnknown => self.to_string(),
            Stays::Pinned(domain) => format!(
                "{no_room}, and {they} {have} a custom domain that reaches {them} by {server}'s address ({domain}), \
                 which only its owner can point at another server: {make_room}"
            ),
            Stays::OnlyBuildHere => format!(
                "{no_room}, and no other server can get {their} build, which was deployed from a folder: {make_room}"
            ),
            Stays::Draining => format!(
                "{short}: {server} is being drained, so the deploy is looked at again where the drain moves {app}"
            ),
            // Not once the app is on the server it moved to, nor with less than its project says since.
            Stays::Moving { to, cause: MoveCause::Memory, memory_mb }
                if to != server && memory_mb >= need_mb =>
            {
                format!(
                    "{app} {are} moving to {to}, which has room for {their} {need_mb} MB: the deploy starts once \
                     {they} {are} there"
                )
            }
            Stays::Moving { .. } | Stays::AwaitsMove { .. } => {
                format!("{short}: {they} move{s} once the move under way is over")
            }
            Stays::Cancelled { server: to, why } => {
                let why = why.as_ref().map(|why| format!(" ({why})")).unwrap_or_default();
                format!(
                    "{no_room}, and {they} could not move to {to}{why}: deploy {them} again to try once more, {connect}"
                )
            }
            Stays::OlderAgents(these) => {
                let (have, update) = match these.servers.as_slice() {
                    [_] => ("has an agent", "that agent"),
                    _ => ("have agents", "one of them"),
                };
                format!(
                    "{needs}, and {} {have} from before an app could have its own memory: update {update}, lower \
                     {}, or connect a server",
                    these.with_that_much(),
                    match self.environment {
                        EnvTarget::Production => format!("{app}'s memory"),
                        EnvTarget::Preview => format!("the memory of {app}"),
                    }
                )
            }
            Stays::OtherProcessor(these) => format!(
                "{needs}, and {} {} another kind of processor than {server}, so what runs now may not run there: \
                 {connect}",
                these.with_that_much(),
                if these.servers.len() == 1 { "has" } else { "have" }
            ),
            Stays::RunsSpread(ids) => format!(
                "{needs}, and {} already {} part of {them}: {connect}",
                only_with_that_much(ids),
                if ids.len() == 1 { "runs" } else { "run" }
            ),
            Stays::NoRoom { most_free_mb, server: most } => format!(
                "{needs}, and no server has that much free (the most is {most_free_mb} MB on {most}): {connect}"
            ),
            Stays::NoOtherServer => format!("{short}, and no other server takes {them}: {connect}"),
        }
    }

    fn words(&self) -> Words {
        words(self.environment)
    }

    fn named(&self) -> String {
        named(&self.app, self.environment)
    }

    fn needs(&self) -> String {
        needs(&self.app, self.environment, self.need_mb)
    }

    fn short(&self) -> String {
        let (Words { they, s, .. }, server) = (self.words(), &self.server);
        format!("{}, and {server}, where {they} run{s}, has room for {} MB", self.needs(), self.room_mb)
    }

    fn no_room(&self) -> String {
        format!("{}, which {} has no room for", self.needs(), self.server)
    }
}

fn words(environment: EnvTarget) -> Words {
    match environment {
        EnvTarget::Production => {
            Words { they: "it", them: "it", their: "its", are: "is", have: "has", s: "s" }
        }
        EnvTarget::Preview => {
            Words { they: "they", them: "them", their: "their", are: "are", have: "have", s: "" }
        }
    }
}

fn named(app: &ProjectSlug, environment: EnvTarget) -> String {
    match environment {
        EnvTarget::Production => app.to_string(),
        EnvTarget::Preview => format!("{app}'s previews"),
    }
}

fn needs(app: &ProjectSlug, environment: EnvTarget, need_mb: u64) -> String {
    format!("{} need{} {need_mb} MB", named(app, environment), words(environment).s)
}

impl PassedBy {
    /// "srv_3, which has that much free,", "srv_3 and srv_4, which have that much free,"; or as the only ones.
    fn with_that_much(&self) -> String {
        if self.only_these {
            return only_with_that_much(&self.servers);
        }
        let have = if self.servers.len() == 1 { "has" } else { "have" };
        format!("{}, which {have} that much free,", named_in_a_row(&self.servers))
    }
}

/// "the only server with that much free, srv_3,", "the servers with that much free, srv_3 and srv_4,".
fn only_with_that_much(ids: &[ServerId]) -> String {
    let servers = if ids.len() == 1 { "only server" } else { "servers" };
    format!("the {servers} with that much free, {},", named_in_a_row(ids))
}

fn named_in_a_row(ids: &[ServerId]) -> String {
    let ids: Vec<String> = ids.iter().map(ToString::to_string).collect();
    listed(&ids)
}

#[cfg(test)]
#[path = "memory_move_words_tests.rs"]
mod tests;
