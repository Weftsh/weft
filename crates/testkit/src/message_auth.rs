//! The `MessageAuth` contract: `weft_testkit::message_auth_contract!(make("secret"))`, where `make` builds
//! an authenticator from a secret.

use weft_ports::MessageAuth;

pub fn accepts_what_it_signed(auth: &impl MessageAuth) {
    for message in [&b""[..], b"{\"ref\":\"refs/heads/main\"}", &[0u8, 255, 7]] {
        assert!(auth.verify(message, &auth.sign(message)));
    }
}

pub fn refuses_a_changed_message_or_tag(auth: &impl MessageAuth) {
    let message = b"{\"ref\":\"refs/heads/main\"}";
    let tag = auth.sign(message);
    assert!(!auth.verify(b"{\"ref\":\"refs/heads/evil\"}", &tag));
    for i in 0..tag.len() {
        let mut changed = tag.clone();
        changed[i] ^= 0x01;
        assert!(!auth.verify(message, &changed), "accepted with byte {i} of the tag changed");
    }
    assert!(!auth.verify(message, &tag[..tag.len() - 1]));
    assert!(!auth.verify(message, &[]));
}

pub fn refuses_a_tag_made_with_another_secret(auth: &impl MessageAuth, other: &impl MessageAuth) {
    let message = b"payload";
    assert!(!auth.verify(message, &other.sign(message)));
}

#[macro_export]
macro_rules! message_auth_contract {
    ($make:expr) => {
        mod message_auth_contract {
            #[allow(unused_imports)]
            use super::*;

            #[test]
            fn accepts_what_it_signed() {
                $crate::message_auth::accepts_what_it_signed(&$make("a secret"));
            }

            #[test]
            fn refuses_a_changed_message_or_tag() {
                $crate::message_auth::refuses_a_changed_message_or_tag(&$make("a secret"));
            }

            #[test]
            fn refuses_a_tag_made_with_another_secret() {
                $crate::message_auth::refuses_a_tag_made_with_another_secret(
                    &$make("a secret"),
                    &$make("another secret"),
                );
            }
        }
    };
}
