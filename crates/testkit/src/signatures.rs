//! The `Signer` and `SignatureCheck` contract: `weft_testkit::signatures_contract!(make_signer, check)`,
//! where `make_signer()` gives a new signer with a key of its own each time.

use weft_ports::{SignatureCheck, Signer};

pub fn checks_what_it_signed(signer: &impl Signer, check: &impl SignatureCheck) {
    let signature = signer.sign(b"a grant for main--shop.preview.test");
    assert!(check.verify(&signer.public_key(), b"a grant for main--shop.preview.test", &signature));
}

pub fn refuses_a_changed_message(signer: &impl Signer, check: &impl SignatureCheck) {
    let signature = signer.sign(b"login=octocat");
    assert!(!check.verify(&signer.public_key(), b"login=octocaT", &signature));
    assert!(!check.verify(&signer.public_key(), b"", &signature));
}

pub fn refuses_another_signers_signature(
    signer: &impl Signer,
    other: &impl Signer,
    check: &impl SignatureCheck,
) {
    let signature = other.sign(b"login=octocat");
    assert!(!check.verify(&signer.public_key(), b"login=octocat", &signature));
    assert_ne!(signer.public_key(), other.public_key());
}

pub fn refuses_garbage_without_panicking(signer: &impl Signer, check: &impl SignatureCheck) {
    let signature = signer.sign(b"message");
    assert!(!check.verify("not a key", b"message", &signature));
    assert!(!check.verify(&signer.public_key(), b"message", b"short"));
    assert!(!check.verify(&signer.public_key(), b"message", &[]));
}

#[macro_export]
macro_rules! signatures_contract {
    ($make:expr, $check:expr) => {
        mod signatures_contract {
            #[allow(unused_imports)]
            use super::*;

            #[test]
            fn checks_what_it_signed() {
                $crate::signatures::checks_what_it_signed(&$make, &$check);
            }

            #[test]
            fn refuses_a_changed_message() {
                $crate::signatures::refuses_a_changed_message(&$make, &$check);
            }

            #[test]
            fn refuses_another_signers_signature() {
                $crate::signatures::refuses_another_signers_signature(&$make, &$make, &$check);
            }

            #[test]
            fn refuses_garbage_without_panicking() {
                $crate::signatures::refuses_garbage_without_panicking(&$make, &$check);
            }
        }
    };
}
