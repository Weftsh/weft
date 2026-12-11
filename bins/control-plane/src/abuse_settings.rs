//! `WEFT_SIGN_UP_MIN_ACCOUNT_DAYS`, `WEFT_PROJECTS_PER_DAY` and `WEFT_SERVERS_PER_DAY` (decision 0088): a hosted
//! control plane's abuse controls, each a whole number of at least 1, and each off when unset; and the API's limits
//! (decision 0184), which every control plane holds callers to.

use weft_domain::allowance::Allowances;

use crate::api_limits::ApiLimits;
use crate::config::ConfigError;

/// What a control plane holds back: on a self-hosted one, only each caller's rate on the API.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct AbuseSettings {
    /// How many days old a GitHub account must be for a team of its own; any, when `None`.
    pub min_account_days: Option<u32>,
    /// How many projects and servers a team may add in a day.
    pub per_day: Allowances,
    /// How many requests the API takes from each caller, team and server (decision 0184).
    pub api: ApiLimits,
}

impl AbuseSettings {
    /// What the control plane says of the hosted controls as it starts; nothing when none is set, as on a self-hosted
    /// one. The API's limits say themselves (`ApiLimits::said`).
    pub fn said(&self) -> Option<String> {
        let mut held = Vec::new();
        if let Some(days) = self.min_account_days {
            held.push(format!(
                "a team of one's own only for a GitHub account at least {} old",
                days_words(days)
            ));
        }
        let Allowances { projects, servers } = self.per_day;
        let counted: Vec<String> = [(projects, "project"), (servers, "server")]
            .into_iter()
            .filter_map(|(n, kind)| n.map(|n| format!("{n} {kind}{}", if n == 1 { "" } else { "s" })))
            .collect();
        if !counted.is_empty() {
            held.push(format!("each team adds at most {} a day", counted.join(" and ")));
        }
        (!held.is_empty()).then(|| format!("held back (decision 0088): {}", held.join("; ")))
    }
}

fn days_words(days: u32) -> String {
    if days == 1 { "1 day".to_owned() } else { format!("{days} days") }
}

/// The settings, read; refused when one is not a whole number of at least 1, or when an account age is asked of a
/// control plane closed to sign-up, where no team is ever made for anyone.
pub(crate) fn abuse(
    get: &impl Fn(&str) -> Option<String>,
    open_sign_up: bool,
) -> Result<AbuseSettings, ConfigError> {
    let settings = AbuseSettings {
        min_account_days: count(get, "WEFT_SIGN_UP_MIN_ACCOUNT_DAYS")?,
        per_day: Allowances {
            projects: count(get, "WEFT_PROJECTS_PER_DAY")?,
            servers: count(get, "WEFT_SERVERS_PER_DAY")?,
        },
        api: crate::api_limits::api_limits(get)?,
    };
    if settings.min_account_days.is_some() && !open_sign_up {
        return Err(ConfigError::AgeWithoutSignUp);
    }
    Ok(settings)
}

/// A whole number of at least 1, or nothing when unset.
fn count(get: &impl Fn(&str) -> Option<String>, name: &'static str) -> Result<Option<u32>, ConfigError> {
    let Some(value) = get(name).map(|v| v.trim().to_owned()).filter(|v| !v.is_empty()) else {
        return Ok(None);
    };
    match value.parse::<u32>() {
        Ok(number) if number >= 1 => Ok(Some(number)),
        _ => Err(ConfigError::BadCount(name, value)),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn read(pairs: &[(&str, &str)], open_sign_up: bool) -> Result<AbuseSettings, ConfigError> {
        let pairs: Vec<(String, String)> =
            pairs.iter().map(|(k, v)| ((*k).to_owned(), (*v).to_owned())).collect();
        abuse(&|name: &str| pairs.iter().find(|(k, _)| k == name).map(|(_, v)| v.clone()), open_sign_up)
    }

    #[test]
    fn holds_nothing_back_unless_the_operator_says() {
        assert_eq!(read(&[], true), Ok(AbuseSettings::default()));
        assert_eq!(read(&[("WEFT_PROJECTS_PER_DAY", " ")], false), Ok(AbuseSettings::default()));
    }

    #[test]
    fn reads_each_as_a_whole_number_of_at_least_one() {
        let read = read(
            &[
                ("WEFT_SIGN_UP_MIN_ACCOUNT_DAYS", "30"),
                ("WEFT_PROJECTS_PER_DAY", "10"),
                ("WEFT_SERVERS_PER_DAY", "3"),
            ],
            true,
        );
        let per_day = Allowances { projects: Some(10), servers: Some(3) };
        assert_eq!(
            read,
            Ok(AbuseSettings { min_account_days: Some(30), per_day, ..AbuseSettings::default() })
        );
    }

    #[test]
    fn refuses_a_value_it_cannot_read_by_naming_the_setting() {
        for bad in ["0", "-1", "ten", "1.5"] {
            let refused = read(&[("WEFT_SERVERS_PER_DAY", bad)], false).unwrap_err();
            assert_eq!(refused, ConfigError::BadCount("WEFT_SERVERS_PER_DAY", bad.to_owned()));
            assert!(refused.to_string().starts_with("WEFT_SERVERS_PER_DAY"), "{refused}");
        }
    }

    #[test]
    fn says_what_it_holds_back_as_it_starts_and_nothing_when_it_holds_nothing() {
        assert_eq!(AbuseSettings::default().said(), None);
        let all = AbuseSettings {
            min_account_days: Some(30),
            per_day: Allowances { projects: Some(10), servers: Some(1) },
            api: ApiLimits::default(),
        };
        assert_eq!(
            all.said().as_deref(),
            Some(
                "held back (decision 0088): a team of one's own only for a GitHub account at least 30 days old; \
                 each team adds at most 10 projects and 1 server a day"
            )
        );
        let servers = AbuseSettings { per_day: Allowances { projects: None, servers: Some(3) }, ..all };
        assert_eq!(
            AbuseSettings { min_account_days: None, ..servers }.said().as_deref(),
            Some("held back (decision 0088): each team adds at most 3 servers a day")
        );
    }

    #[test]
    fn refuses_an_account_age_where_no_team_is_ever_made() {
        let refused = read(&[("WEFT_SIGN_UP_MIN_ACCOUNT_DAYS", "30")], false);
        assert_eq!(refused, Err(ConfigError::AgeWithoutSignUp));
    }
}
