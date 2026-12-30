//! The `Passwords` contract: `weft_testkit::passwords_contract!(make())`.

use weft_ports::{NotADigest, Passwords};

const PASSWORD: &str = "correct horse battery staple";

pub fn a_digest_is_of_its_own_password_alone(passwords: &impl Passwords) {
    let digest = passwords.digest(PASSWORD).unwrap();
    assert!(passwords.is(PASSWORD, &digest));
    for other in ["", "Correct horse battery staple", "correct horse battery staple ", digest.as_str()] {
        assert!(!passwords.is(other, &digest), "{other}");
    }
}

pub fn two_digests_of_one_password_differ_and_neither_shows_it(passwords: &impl Passwords) {
    let (a, b) = (passwords.digest(PASSWORD).unwrap(), passwords.digest(PASSWORD).unwrap());
    assert_ne!(a.as_str(), b.as_str());
    assert!(passwords.is(PASSWORD, &a) && passwords.is(PASSWORD, &b));
    assert!(!a.as_str().contains(PASSWORD));
    assert!(!format!("{a:?}").contains(a.as_str()), "a digest shows in a log");
}

pub fn reads_a_digest_it_made_and_never_a_password(passwords: &impl Passwords) {
    let digest = passwords.digest(PASSWORD).unwrap();
    let read = passwords.read(digest.as_str()).unwrap();
    assert_eq!(read, digest);
    assert!(passwords.is(PASSWORD, &read));
    for text in ["", PASSWORD, "$", "p4$$word-with-$igns-in-it"] {
        assert_eq!(passwords.read(text), Err(NotADigest), "{text}");
    }
}

#[macro_export]
macro_rules! passwords_contract {
    ($make:expr) => {
        mod passwords_contract {
            #[allow(unused_imports)]
            use super::*;

            #[test]
            fn a_digest_is_of_its_own_password_alone() {
                $crate::passwords::a_digest_is_of_its_own_password_alone(&$make);
            }

            #[test]
            fn two_digests_of_one_password_differ_and_neither_shows_it() {
                $crate::passwords::two_digests_of_one_password_differ_and_neither_shows_it(&$make);
            }

            #[test]
            fn reads_a_digest_it_made_and_never_a_password() {
                $crate::passwords::reads_a_digest_it_made_and_never_a_password(&$make);
            }
        }
    };
}
