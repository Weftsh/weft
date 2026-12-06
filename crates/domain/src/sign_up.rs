//! Who gets a team of their own on a control plane open to sign-up (decision 0041): on a hosted one, a GitHub account
//! at least so many days old (decision 0088).

use std::fmt;
use std::time::Duration;

use crate::{GitHubLogin, Timestamp};

const DAY: Duration = Duration::from_secs(24 * 3600);

/// Why someone on no team gets no team of their own yet, said to them.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum TooNew {
    /// GitHub's word on when the account was made is not at hand: a token, or a session from before it was kept.
    Unknown(GitHubLogin),
    /// The account is `old` whole days old, and needs `needs`: `wait` more days, rounded up.
    Days { login: GitHubLogin, old: u64, needs: u32, wait: u64 },
}

/// "1 day", "27 days".
fn days(count: u64) -> String {
    format!("{count} day{}", if count == 1 { "" } else { "s" })
}

impl fmt::Display for TooNew {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Unknown(login) => write!(
                f,
                "GitHub has not said how old {login}'s account is: sign in with GitHub again for a team of your own \
                 here. A member of a team can add you now with `weft members add {login}`."
            ),
            Self::Days { login, old, needs, wait } => write!(
                f,
                "{login}'s GitHub account is {} old: a team of your own here needs one at least {} old, in {}. A \
                 member of a team can add you now with `weft members add {login}`.",
                days(*old),
                days(u64::from(*needs)),
                days(*wait)
            ),
        }
    }
}

impl std::error::Error for TooNew {}

/// Whether `login`'s GitHub account, made at `made` as GitHub said, is old enough at `now` for a team of its own,
/// when the control plane asks for `needs` days (`WEFT_SIGN_UP_MIN_ACCOUNT_DAYS`); any account is, when it asks for
/// none.
pub fn old_enough(
    login: &GitHubLogin,
    made: Option<Timestamp>,
    needs: Option<u32>,
    now: Timestamp,
) -> Result<(), TooNew> {
    let Some(needs) = needs else { return Ok(()) };
    let Some(made) = made else { return Err(TooNew::Unknown(login.clone())) };
    let needed = DAY * needs;
    let age = now.since(made);
    if age >= needed {
        return Ok(());
    }
    let day = DAY.as_millis();
    let left = (needed - age).as_millis();
    let whole = |millis: u128| u64::try_from(millis).unwrap_or(u64::MAX);
    Err(TooNew::Days {
        login: login.clone(),
        old: whole(age.as_millis() / day),
        needs,
        wait: whole(left.div_ceil(day)),
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    const DAY_MS: u64 = 24 * 3600 * 1000;

    fn monalisa() -> GitHubLogin {
        GitHubLogin::parse("monalisa").unwrap()
    }

    fn at_day(day: u64) -> Timestamp {
        Timestamp::from_millis(400 * DAY_MS + day * DAY_MS)
    }

    #[test]
    fn any_account_is_old_enough_where_no_age_is_asked() {
        assert_eq!(old_enough(&monalisa(), None, None, at_day(0)), Ok(()));
        assert_eq!(old_enough(&monalisa(), Some(at_day(0)), None, at_day(0)), Ok(()));
    }

    #[test]
    fn an_account_old_enough_from_the_day_it_turns_that_old() {
        assert_eq!(old_enough(&monalisa(), Some(at_day(0)), Some(30), at_day(30)), Ok(()));
        assert_eq!(old_enough(&monalisa(), Some(at_day(0)), Some(30), at_day(400)), Ok(()));
    }

    #[test]
    fn a_new_account_is_told_how_old_it_is_and_how_long_to_wait() {
        let refused = old_enough(&monalisa(), Some(at_day(0)), Some(30), at_day(3)).unwrap_err();
        assert_eq!(refused, TooNew::Days { login: monalisa(), old: 3, needs: 30, wait: 27 });
        assert_eq!(
            refused.to_string(),
            "monalisa's GitHub account is 3 days old: a team of your own here needs one at least 30 days old, in 27 \
             days. A member of a team can add you now with `weft members add monalisa`."
        );
        let an_hour_short = Timestamp::from_millis(at_day(30).as_millis() - 3_600_000);
        let refused = old_enough(&monalisa(), Some(at_day(0)), Some(30), an_hour_short).unwrap_err();
        assert_eq!(refused, TooNew::Days { login: monalisa(), old: 29, needs: 30, wait: 1 });
        assert!(
            refused.to_string().contains(
                "is 29 days old: a team of your own here needs one at least 30 days old, in 1 day."
            )
        );
    }

    #[test]
    fn an_account_of_unknown_age_signs_in_again() {
        let refused = old_enough(&monalisa(), None, Some(30), at_day(3)).unwrap_err();
        assert_eq!(refused, TooNew::Unknown(monalisa()));
        assert!(
            refused.to_string().starts_with("GitHub has not said how old monalisa's account is"),
            "{refused}"
        );
    }
}
