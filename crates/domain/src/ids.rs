//! Identifiers. Generated outside the domain (an `Ids` port) and only checked here, so tests can choose them.

use std::fmt;

#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
#[error("`{0}` is not an id: ids are 1 to 64 characters of a-z, 0-9, `_` and `-`")]
pub struct InvalidId(pub String);

macro_rules! id {
    ($(#[$doc:meta])* $name:ident) => {
        $(#[$doc])*
        #[derive(Debug, Clone, PartialEq, Eq, PartialOrd, Ord, Hash)]
        pub struct $name(String);

        impl $name {
            pub fn parse(value: &str) -> Result<Self, InvalidId> {
                if is_id(value) { Ok(Self(value.to_owned())) } else { Err(InvalidId(value.to_owned())) }
            }

            pub fn as_str(&self) -> &str {
                &self.0
            }
        }

        impl fmt::Display for $name {
            fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
                f.write_str(&self.0)
            }
        }
    };
}

id!(
    /// A team: the owner of servers, projects and tokens.
    TeamId
);
id!(
    /// A project: one repo deployed as one app.
    ProjectId
);
id!(
    /// A server the team connected or the autoscaler created.
    ServerId
);
id!(
    /// An immutable build of a project at one commit.
    RevisionId
);
id!(
    /// Work handed to an agent: a build, a freeze, a restore.
    JobId
);
id!(
    /// A background job an app or a person queued (decision 0057).
    BackgroundJobId
);
id!(
    /// One move of an app from one server to another (decision 0071).
    MoveId
);
id!(
    /// A folder packed and uploaded to deploy (decision 0096).
    UploadId
);
id!(
    /// A marketplace service instance the team provisioned (decision 0214).
    ServiceId
);
id!(
    /// One BYO-S3 backup of a marketplace service (decision 0214).
    BackupId
);
id!(
    /// One backup or restore a server was asked to run on a marketplace service: what it answers with (decision 0214).
    ServiceWorkId
);

impl TeamId {
    /// The team a fresh install starts with, before GitHub sign-in creates teams of their own.
    pub fn first() -> Self {
        Self("team_default".to_owned())
    }

    /// The demo's (decision 2431), which is nobody's: every team's own id starts with `team_`, and no store has this one.
    pub fn demo() -> Self {
        Self("demo".to_owned())
    }

    /// The team open sign-up makes for the first account to come under `login` (decision 0041,
    /// `specs/tla/SignUp.tla`): named for the login, under a prefix no other team has. Another account that comes
    /// under it later gets a team with an id of its own (`AccountStore::found_team`), so this name alone never says
    /// whose team it is. A GitHub login is at most 39 lowercase letters, digits and hyphens, so the name is always an
    /// id.
    pub fn own(login: &crate::GitHubLogin) -> Self {
        Self(format!("team_gh_{}", login.as_str()))
    }
}

pub(crate) fn is_id(value: &str) -> bool {
    !value.is_empty()
        && value.len() <= 64
        && value.chars().all(|c| c.is_ascii_lowercase() || c.is_ascii_digit() || c == '_' || c == '-')
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn accepts_generated_ids_and_refuses_anything_else() {
        assert_eq!(RevisionId::parse("rev_01hx").map(|id| id.to_string()), Ok("rev_01hx".to_owned()));
        assert!(RevisionId::parse("").is_err());
        assert!(RevisionId::parse("Rev 1").is_err());
        assert!(RevisionId::parse(&"a".repeat(65)).is_err());
    }

    #[test]
    fn a_persons_own_team_is_named_for_their_login_and_is_never_the_first_team() {
        let login = |text: &str| crate::GitHubLogin::parse(text).unwrap();
        assert_eq!(TeamId::own(&login("MonaLisa")).as_str(), "team_gh_monalisa");
        assert_eq!(TeamId::own(&login("monalisa")), TeamId::own(&login("MonaLisa")));
        // A GitHub user called `default` signs up into a team of their own, not the operator's.
        assert_ne!(TeamId::own(&login("default")), TeamId::first());
        let longest = login(&"a".repeat(39));
        assert_eq!(TeamId::parse(TeamId::own(&longest).as_str()), Ok(TeamId::own(&longest)));
    }
}
