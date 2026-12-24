//! Whether the control plane's own log lines go to its operator's PostHog project, and from which level (decision
//! 0262): `WEFT_POSTHOG_LOGS` and `WEFT_POSTHOG_LOGS_LEVEL`. Off unless the operator says `1`, and beside the key of
//! that project, `WEFT_POSTHOG_KEY`, alone.

use tracing::Level;

use crate::config::PostHogSettings;
use crate::egress::posthog_at;

/// Reads both settings through `get`: the level lines are sent from, or nothing when they are not sent. Any value it
/// does not know is refused, naming the setting, and so is sending with no project (`posthog`) to send to.
pub fn sent_from(
    posthog: Option<&PostHogSettings>,
    get: impl Fn(&str) -> Option<String>,
) -> Result<Option<Level>, String> {
    let read = |name: &str| get(name).map(|value| value.trim().to_owned()).unwrap_or_default();
    let (on, level) = (read("WEFT_POSTHOG_LOGS"), read("WEFT_POSTHOG_LOGS_LEVEL"));
    let on = match on.as_str() {
        "" | "0" => false,
        "1" => true,
        other => {
            return Err(format!(
                "WEFT_POSTHOG_LOGS `{other}` is not 1 (the control plane's own log lines go to PostHog) or 0 (they do \
                 not)"
            ));
        }
    };
    let level = match level.as_str() {
        "error" => Level::ERROR,
        "" | "warn" => Level::WARN,
        "info" => Level::INFO,
        other => return Err(format!("WEFT_POSTHOG_LOGS_LEVEL `{other}` is not error, warn or info")),
    };
    if on && posthog.is_none() {
        return Err(
            "WEFT_POSTHOG_LOGS=1 needs WEFT_POSTHOG_KEY, the key of the PostHog project the lines go to"
                .to_owned(),
        );
    }
    Ok(on.then_some(level))
}

/// The line the control plane says of it as it starts.
pub fn said(posthog: Option<&PostHogSettings>, from: Option<Level>) -> String {
    match (posthog, from) {
        (Some(posthog), Some(level)) => format!(
            "the control plane's own log lines go to PostHog at {}, from level {} (WEFT_POSTHOG_LOGS_LEVEL)",
            posthog_at(posthog),
            level.as_str().to_lowercase()
        ),
        _ => "the control plane's own log lines are sent nowhere (set WEFT_POSTHOG_LOGS=1, beside WEFT_POSTHOG_KEY, \
              to send them to PostHog)"
            .to_owned(),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn read(key: bool, on: Option<&str>, level: Option<&str>) -> Result<Option<Level>, String> {
        let posthog = PostHogSettings { host: "https://eu.i.posthog.com".to_owned(), key: "phc".to_owned() };
        sent_from(key.then_some(&posthog), |name| match name {
            "WEFT_POSTHOG_LOGS" => on.map(str::to_owned),
            "WEFT_POSTHOG_LOGS_LEVEL" => level.map(str::to_owned),
            _ => None,
        })
    }

    #[test]
    fn sends_nothing_unless_it_says_one_whether_or_not_there_is_a_key() {
        for off in [None, Some(""), Some("0"), Some(" ")] {
            assert_eq!(read(true, off, None), Ok(None));
            assert_eq!(read(false, off, Some("info")), Ok(None));
        }
    }

    #[test]
    fn sends_from_warn_unless_it_names_another_level() {
        for (named, level) in [
            (None, Level::WARN),
            (Some(""), Level::WARN),
            (Some("warn"), Level::WARN),
            (Some("error"), Level::ERROR),
            (Some(" info "), Level::INFO),
        ] {
            assert_eq!(read(true, Some("1"), named), Ok(Some(level)));
        }
    }

    #[test]
    fn refuses_any_other_value_naming_the_setting_even_while_it_is_off() {
        for value in ["true", "yes", "2"] {
            let error = read(true, Some(value), None).unwrap_err();
            assert!(error.starts_with(&format!("WEFT_POSTHOG_LOGS `{value}` is not 1")), "{error}");
        }
        for value in ["debug", "WARN", "1"] {
            for on in [Some("1"), None] {
                let error = read(true, on, Some(value)).unwrap_err();
                assert_eq!(error, format!("WEFT_POSTHOG_LOGS_LEVEL `{value}` is not error, warn or info"));
            }
        }
    }

    #[test]
    fn refuses_to_send_with_no_project_to_send_to() {
        let error = read(false, Some("1"), None).unwrap_err();
        assert!(error.contains("WEFT_POSTHOG_LOGS=1 needs WEFT_POSTHOG_KEY"), "{error}");
    }

    /// What weft.sh is told: `cargo xtask check` holds that file to values this knows, and this holds this to the file.
    #[test]
    fn starts_with_what_the_hosted_control_plane_is_told() {
        let told = include_str!("../../../.github/deploy/control-plane.public.env");
        let posthog =
            PostHogSettings { host: "https://us.i.posthog.com".to_owned(), key: "phc_1".to_owned() };
        let read = sent_from(Some(&posthog), |name| {
            let settings = told.lines().filter(|line| !line.starts_with('#'));
            settings
                .filter_map(|line| line.split_once('='))
                .find(|(is, _)| *is == name)
                .map(|(_, to)| to.to_owned())
        });
        assert!(read.is_ok(), "{read:?}");
    }

    #[test]
    fn says_where_the_lines_go_and_from_which_level_or_that_they_do_not() {
        let posthog =
            PostHogSettings { host: "https://eu.i.posthog.com".to_owned(), key: "phc_1".to_owned() };
        assert_eq!(
            said(Some(&posthog), Some(Level::INFO)),
            "the control plane's own log lines go to PostHog at eu.i.posthog.com:443, from level info \
             (WEFT_POSTHOG_LOGS_LEVEL)"
        );
        assert!(said(Some(&posthog), None).contains("are sent nowhere"));
    }

    #[test]
    fn never_says_a_password_the_address_holds() {
        for host in
            ["https://weft:the/proxy@password@posthog.example.com", "weft:password@posthog.example.com"]
        {
            let posthog = PostHogSettings { host: host.to_owned(), key: "phc_1".to_owned() };
            let said = said(Some(&posthog), Some(Level::WARN));
            assert!(!said.contains("password") && !said.contains("weft:"), "{said}");
        }
    }
}
