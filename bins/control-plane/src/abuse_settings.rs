//! `WEFT_SIGN_UP_MIN_ACCOUNT_DAYS`, `WEFT_PROJECTS_PER_DAY` and `WEFT_SERVERS_PER_DAY` (decision 0088): a hosted
//! control plane's abuse controls, each a whole number of at least 1, and each off when unset.

use weft_domain::allowance::Allowances;

use crate::config::ConfigError;

/// What a hosted control plane holds back; nothing, on a self-hosted one.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct AbuseSettings {
    /// How many days old a GitHub account must be for a team of its own; any, when `None`.
    pub min_account_days: Option<u32>,
    /// How many projects and servers a team may add in a day.
    pub per_day: Allowances,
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
        assert_eq!(read, Ok(AbuseSettings { min_account_days: Some(30), per_day }));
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
    fn refuses_an_account_age_where_no_team_is_ever_made() {
        let refused = read(&[("WEFT_SIGN_UP_MIN_ACCOUNT_DAYS", "30")], false);
        assert_eq!(refused, Err(ConfigError::AgeWithoutSignUp));
    }
}
