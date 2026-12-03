//! When a project's apps freeze once nothing has asked them for anything (decision 0051): each project says it
//! for its previews and for production apart. Left to the default, previews freeze after the operator's minutes
//! (`WEFT_FREEZE_PREVIEWS_AFTER`) and production stays on, as the PRD has it.

use crate::env::EnvTarget;

/// The longest an app may be left idle before it freezes: a week. Longer would be never in all but name.
pub const MAX_IDLE_MINUTES: u32 = 7 * 24 * 60;

/// When an app of one environment freezes.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum FreezeAfter {
    /// What the platform does: previews after the operator's minutes, production never.
    #[default]
    Default,
    /// Always on.
    Never,
    /// After this many minutes with no request, from 1 to `MAX_IDLE_MINUTES`.
    Minutes(u32),
}

#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
#[error("`{0}` is not a number of idle minutes from 1 to 10080, `never` or `default`")]
pub struct FreezeAfterError(pub String);

impl FreezeAfter {
    /// `default`, `never`, or a whole number of minutes from 1 to a week.
    pub fn parse(text: &str) -> Result<Self, FreezeAfterError> {
        match text.trim() {
            "default" => Ok(Self::Default),
            "never" => Ok(Self::Never),
            minutes => match minutes.parse::<u32>() {
                Ok(n @ 1..=MAX_IDLE_MINUTES) => Ok(Self::Minutes(n)),
                _ => Err(FreezeAfterError(text.to_owned())),
            },
        }
    }

    /// As a store keeps it: nothing for the default, 0 for never, else the minutes.
    #[must_use]
    pub const fn stored(self) -> Option<u32> {
        match self {
            Self::Default => None,
            Self::Never => Some(0),
            Self::Minutes(minutes) => Some(minutes),
        }
    }

    /// What `stored` made.
    #[must_use]
    pub const fn from_stored(stored: Option<u32>) -> Self {
        match stored {
            None => Self::Default,
            Some(0) => Self::Never,
            Some(minutes) => Self::Minutes(minutes),
        }
    }
}

impl std::fmt::Display for FreezeAfter {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::Default => f.write_str("default"),
            Self::Never => f.write_str("never"),
            Self::Minutes(minutes) => write!(f, "{minutes}"),
        }
    }
}

/// When a project's previews and its production freeze.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct FreezePolicy {
    pub previews: FreezeAfter,
    pub production: FreezeAfter,
}

impl FreezePolicy {
    /// After how many idle seconds an app of `environment` freezes, `None` for never. `previews_default` is the
    /// operator's for previews, in seconds (`None`: previews stay on); production's default is never.
    #[must_use]
    pub fn after_seconds(&self, environment: EnvTarget, previews_default: Option<u64>) -> Option<u64> {
        let (setting, default) = match environment {
            EnvTarget::Production => (self.production, None),
            EnvTarget::Preview => (self.previews, previews_default),
        };
        match setting {
            FreezeAfter::Default => default,
            FreezeAfter::Never => None,
            FreezeAfter::Minutes(minutes) => Some(u64::from(minutes) * 60),
        }
    }

    /// In idle minutes, as `after_seconds` would have it: what a person is shown.
    #[must_use]
    pub fn after_minutes(&self, environment: EnvTarget, previews_default: Option<u64>) -> Option<u64> {
        self.after_seconds(environment, previews_default).map(|seconds| seconds.div_ceil(60))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn previews_freeze_after_the_operators_minutes_and_production_stays_on_by_default() {
        let policy = FreezePolicy::default();
        assert_eq!(policy.after_seconds(EnvTarget::Preview, Some(900)), Some(900));
        assert_eq!(policy.after_seconds(EnvTarget::Preview, None), None);
        assert_eq!(policy.after_seconds(EnvTarget::Production, Some(900)), None);
    }

    #[test]
    fn a_project_says_when_each_of_its_environments_freezes() {
        let policy = FreezePolicy { previews: FreezeAfter::Never, production: FreezeAfter::Minutes(30) };
        assert_eq!(policy.after_seconds(EnvTarget::Preview, Some(900)), None);
        assert_eq!(policy.after_seconds(EnvTarget::Production, None), Some(1800));
        assert_eq!(policy.after_minutes(EnvTarget::Production, None), Some(30));
        let sooner = FreezePolicy { previews: FreezeAfter::Minutes(5), ..FreezePolicy::default() };
        assert_eq!(sooner.after_seconds(EnvTarget::Preview, Some(900)), Some(300));
    }

    #[test]
    fn reads_minutes_never_and_default_and_nothing_else() {
        assert_eq!(FreezeAfter::parse(" 15 "), Ok(FreezeAfter::Minutes(15)));
        assert_eq!(FreezeAfter::parse("10080"), Ok(FreezeAfter::Minutes(MAX_IDLE_MINUTES)));
        assert_eq!(FreezeAfter::parse("never"), Ok(FreezeAfter::Never));
        assert_eq!(FreezeAfter::parse("default"), Ok(FreezeAfter::Default));
        for wrong in ["0", "10081", "-5", "15m", "soon", "", "1.5"] {
            assert_eq!(FreezeAfter::parse(wrong), Err(FreezeAfterError(wrong.to_owned())), "{wrong}");
        }
    }

    #[test]
    fn is_kept_and_read_back_unchanged() {
        for after in
            [FreezeAfter::Default, FreezeAfter::Never, FreezeAfter::Minutes(1), FreezeAfter::Minutes(60)]
        {
            assert_eq!(FreezeAfter::from_stored(after.stored()), after);
            assert_eq!(FreezeAfter::parse(&after.to_string()), Ok(after));
        }
    }
}
