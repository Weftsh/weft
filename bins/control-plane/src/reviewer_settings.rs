//! `WEFT_DEMO_REVIEWER_EMAIL` and `WEFT_DEMO_REVIEWER_DIGEST` (decision 2432): who may sign in to the demo with a
//! password, and the Argon2id digest of that password. Neither is ever printed: an error names the setting alone, as the
//! digest's may hold the password itself, put there by mistake.

use weft_ports::{PasswordDigest, Passwords};

const EMAIL: &str = "WEFT_DEMO_REVIEWER_EMAIL";
const DIGEST: &str = "WEFT_DEMO_REVIEWER_DIGEST";

/// The one reviewer an operator lets in.
#[derive(Clone, PartialEq, Eq)]
pub struct ReviewerSettings {
    pub email: String,
    pub digest: PasswordDigest,
}

impl std::fmt::Debug for ReviewerSettings {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str("ReviewerSettings(<hidden>)")
    }
}

#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
pub enum ReviewerError {
    #[error("{0} is not set: set both {EMAIL} and {DIGEST}, or neither")]
    Half(&'static str),
    #[error("{EMAIL} is not an email address: it has no `@`")]
    NoEmail,
    #[error(
        "{DIGEST} is not an Argon2id digest (`$argon2id$v=19$m=…,t=…,p=…$salt$hash`) that takes at most 64 MiB and 16 \
         passes to check: make one with `weft-control-plane digest-password`, and put it between single quotes"
    )]
    NoDigest,
}

/// The reviewer, when both settings are there.
pub(crate) fn reviewer(
    get: &impl Fn(&str) -> Option<String>,
    passwords: &impl Passwords,
) -> Result<Option<ReviewerSettings>, ReviewerError> {
    let set = |name| get(name).map(|value| value.trim().to_owned()).filter(|value| !value.is_empty());
    let (email, digest) = match (set(EMAIL), set(DIGEST)) {
        (None, None) => return Ok(None),
        (Some(_), None) => return Err(ReviewerError::Half(DIGEST)),
        (None, Some(_)) => return Err(ReviewerError::Half(EMAIL)),
        (Some(email), Some(digest)) => (email, digest),
    };
    if !email.contains('@') {
        return Err(ReviewerError::NoEmail);
    }
    let digest = passwords.read(&digest).map_err(|_| ReviewerError::NoDigest)?;
    Ok(Some(ReviewerSettings { email, digest }))
}

#[cfg(test)]
mod tests {
    use weft_adapter_fakes::TestPasswords;

    use super::*;

    const PASSWORD: &str = "a password by mistake";

    fn read(vars: &[(&str, &str)]) -> Result<Option<ReviewerSettings>, ReviewerError> {
        let vars: Vec<(String, String)> =
            vars.iter().map(|(k, v)| ((*k).to_owned(), (*v).to_owned())).collect();
        reviewer(
            &|name: &str| vars.iter().find(|(k, _)| k == name).map(|(_, v)| v.clone()),
            &TestPasswords::default(),
        )
    }

    fn digest() -> PasswordDigest {
        TestPasswords::default().digest(PASSWORD).unwrap()
    }

    #[test]
    fn is_there_with_both_settings_and_not_with_neither() {
        assert_eq!(read(&[]), Ok(None));
        assert_eq!(read(&[(EMAIL, " "), (DIGEST, "")]), Ok(None));
        let digest = digest();
        let both = read(&[(EMAIL, " Reviewer@example.com "), (DIGEST, digest.as_str())]);
        assert_eq!(both, Ok(Some(ReviewerSettings { email: "Reviewer@example.com".to_owned(), digest })));
    }

    #[test]
    fn names_the_setting_that_is_wrong_and_never_its_value() {
        let digest = digest();
        let digest = digest.as_str();
        for (vars, refused, named) in [
            (vec![(EMAIL, "r@example.com")], ReviewerError::Half(DIGEST), DIGEST),
            (vec![(DIGEST, digest)], ReviewerError::Half(EMAIL), EMAIL),
            (vec![(EMAIL, "r.example.com"), (DIGEST, digest)], ReviewerError::NoEmail, EMAIL),
            (vec![(EMAIL, "r@example.com"), (DIGEST, PASSWORD)], ReviewerError::NoDigest, DIGEST),
        ] {
            let error = read(&vars).unwrap_err();
            assert_eq!(error, refused);
            let said = format!("{error} {error:?}");
            assert!(error.to_string().starts_with(named), "{said}");
            for (_, value) in vars {
                assert!(!said.contains(value), "{said}");
            }
        }
    }

    #[test]
    fn shows_neither_value() {
        let digest = digest();
        let shown = format!("{:?}", read(&[(EMAIL, "r@example.com"), (DIGEST, digest.as_str())]).unwrap());
        assert!(!shown.contains("example.com") && !shown.contains(digest.as_str()), "{shown}");
    }
}
