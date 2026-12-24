//! What a deploy waits behind, in words: a server that could take it is at work on another job. Why no server can take
//! it is `NoPlacement`'s to say, and comes first.

use crate::ids::{ProjectId, ServerId};

/// What the server a deploy waits for is at work on.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum WorksOn {
    /// A build of this project's.
    Build(ProjectId),
    /// An older deploy of the very app that waits, which is built one deploy after the other.
    EarlierDeploy(ProjectId),
    /// A one-off command of this project's (decision 0083).
    Command(ProjectId),
}

/// A deploy nobody has begun to build, behind the job a server is at work on.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Behind {
    /// The server at work.
    pub server: ServerId,
    pub works_on: WorksOn,
    /// How many builds that wait for the deploy's own server come before it.
    pub before: usize,
    /// The idle server that could build it now, were the team's bucket there to hand the build over in (decision 0094).
    pub could_build: Option<ServerId>,
}

impl Behind {
    /// In a person's words. `name_of` says what a project is called, or nothing when whoever asks may not see it.
    pub fn said(&self, bucket: bool, name_of: impl Fn(&ProjectId) -> Option<String>) -> String {
        let named = |project: &ProjectId| name_of(project).unwrap_or_else(|| "another app".to_owned());
        let work = match &self.works_on {
            WorksOn::Build(project) => format!("building {}", named(project)),
            WorksOn::EarlierDeploy(project) => format!("building an earlier deploy of {}", named(project)),
            WorksOn::Command(project) => format!("running a command for {}", named(project)),
        };
        let place = match self.before {
            0 => "this build is next in line".to_owned(),
            1 => "1 more build comes before this one".to_owned(),
            more => format!("{more} more builds come before this one"),
        };
        let help = match &self.could_build {
            Some(idle) if !bucket => {
                format!(". With a bucket connected (`weft storage connect`), {idle} could build it now")
            }
            _ => String::new(),
        };
        format!("{} is {work}, and {place}{help}", self.server)
    }
}

#[cfg(test)]
#[path = "waits_tests.rs"]
mod tests;
