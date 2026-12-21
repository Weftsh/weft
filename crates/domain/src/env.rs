//! A project's environment variables: names a shell accepts, and which environments each value is for.
//! Values are secrets and never live here in the clear for longer than a request: stores keep them sealed.

use std::collections::BTreeSet;
use std::fmt;

/// Longest name accepted; far beyond any real one, short enough to keep listings readable.
pub const MAX_ENV_NAME_LEN: usize = 256;
/// Largest value accepted, as Vercel allows (64 KB per variable).
pub const MAX_ENV_VALUE_LEN: usize = 64 * 1024;

#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
pub enum EnvError {
    #[error("a variable needs a name")]
    EmptyName,
    #[error("a variable's name is at most {MAX_ENV_NAME_LEN} characters")]
    NameTooLong,
    #[error("`{0}` is not a variable name: use letters, digits and `_`, not starting with a digit")]
    InvalidName(String),
    #[error("Weft sets {0} itself: pick another name")]
    Reserved(String),
    #[error("a variable needs a value")]
    EmptyValue,
    #[error("a variable's value is at most 64 KB")]
    ValueTooLong,
    #[error("`{0}` is not an environment: use production, preview, or both")]
    UnknownEnvironment(String),
}

/// A variable's name, as a POSIX shell accepts it: `DATABASE_URL`.
#[derive(Debug, Clone, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct EnvName(String);

impl EnvName {
    pub fn parse(name: &str) -> Result<Self, EnvError> {
        let first = name.chars().next().ok_or(EnvError::EmptyName)?;
        if name.len() > MAX_ENV_NAME_LEN {
            return Err(EnvError::NameTooLong);
        }
        let valid = (first.is_ascii_alphabetic() || first == '_')
            && name.chars().all(|c| c.is_ascii_alphanumeric() || c == '_');
        if !valid {
            return Err(EnvError::InvalidName(name.to_owned()));
        }
        // `PORT` is where an app must listen, and `WEFT_*` is the platform's own namespace.
        if name == "PORT" || name.starts_with("WEFT_") {
            return Err(EnvError::Reserved(name.to_owned()));
        }
        Ok(Self(name.to_owned()))
    }

    pub fn as_str(&self) -> &str {
        &self.0
    }
}

impl fmt::Display for EnvName {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(&self.0)
    }
}

/// Where a variable applies: production (the production branch's builds) or previews (every other branch).
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub enum EnvTarget {
    Production,
    Preview,
}

impl EnvTarget {
    pub const ALL: [Self; 2] = [Self::Production, Self::Preview];

    pub const fn as_str(self) -> &'static str {
        match self {
            Self::Production => "production",
            Self::Preview => "preview",
        }
    }

    pub fn parse(text: &str) -> Result<Self, EnvError> {
        match text.trim() {
            "production" => Ok(Self::Production),
            "preview" => Ok(Self::Preview),
            other => Err(EnvError::UnknownEnvironment(other.to_owned())),
        }
    }

    /// `production`, `preview`, a comma-separated list of them, `both` or `all`; empty means both.
    pub fn parse_list(text: &str) -> Result<BTreeSet<Self>, EnvError> {
        if matches!(text.trim(), "" | "all" | "both") {
            return Ok(Self::ALL.into_iter().collect());
        }
        text.split(',').map(Self::parse).collect()
    }

    /// The environment a build of `branch` runs in.
    pub fn for_branch(branch: &str, production_branch: &str) -> Self {
        if branch == production_branch { Self::Production } else { Self::Preview }
    }
}

impl fmt::Display for EnvTarget {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(self.as_str())
    }
}

/// Checks a value before it is sealed.
pub fn check_env_value(value: &str) -> Result<(), EnvError> {
    if value.len() > MAX_ENV_VALUE_LEN { Err(EnvError::ValueTooLong) } else { Ok(()) }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn accepts_the_names_a_shell_accepts() {
        for name in ["DATABASE_URL", "_private", "a", "NEXT_PUBLIC_API_URL", "x9"] {
            assert_eq!(EnvName::parse(name).unwrap().as_str(), name);
        }
    }

    #[test]
    fn refuses_names_a_shell_would_not_take() {
        for name in ["9LIVES", "MY-VAR", "MY VAR", "A=B", "ÉTÉ", "$HOME"] {
            assert!(matches!(EnvName::parse(name), Err(EnvError::InvalidName(_))), "{name}");
        }
        assert_eq!(EnvName::parse(""), Err(EnvError::EmptyName));
        assert_eq!(EnvName::parse(&"A".repeat(257)), Err(EnvError::NameTooLong));
    }

    #[test]
    fn keeps_the_platforms_own_names() {
        assert_eq!(EnvName::parse("PORT"), Err(EnvError::Reserved("PORT".to_owned())));
        assert!(matches!(EnvName::parse("WEFT_TOKEN"), Err(EnvError::Reserved(_))));
        assert!(EnvName::parse("PORTAL").is_ok());
    }

    #[test]
    fn reads_environments_and_lists_of_them() {
        let both: BTreeSet<EnvTarget> = EnvTarget::ALL.into_iter().collect();
        assert_eq!(EnvTarget::parse_list("").unwrap(), both);
        assert_eq!(EnvTarget::parse_list("all").unwrap(), both);
        // `weft env set --help` says `--environment both`, so `both` names both, as leaving it out does.
        assert_eq!(EnvTarget::parse_list("both").unwrap(), both);
        assert_eq!(EnvTarget::parse_list(" both ").unwrap(), both);
        assert_eq!(EnvTarget::parse_list("preview, production").unwrap(), both);
        assert_eq!(EnvTarget::parse_list("preview").unwrap(), [EnvTarget::Preview].into_iter().collect());
        assert_eq!(EnvTarget::parse_list("staging"), Err(EnvError::UnknownEnvironment("staging".to_owned())));
    }

    #[test]
    fn builds_of_the_production_branch_get_production_values() {
        assert_eq!(EnvTarget::for_branch("main", "main"), EnvTarget::Production);
        assert_eq!(EnvTarget::for_branch("feature/x", "main"), EnvTarget::Preview);
    }

    #[test]
    fn refuses_values_over_64_kb() {
        assert!(check_env_value(&"x".repeat(64 * 1024)).is_ok());
        assert_eq!(check_env_value(&"x".repeat(64 * 1024 + 1)), Err(EnvError::ValueTooLong));
    }
}
