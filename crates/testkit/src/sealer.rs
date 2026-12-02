//! The `Sealer` contract: `weft_testkit::sealer_contract!(make())`.

use weft_ports::Sealer;

pub fn opens_what_it_sealed(sealer: &impl Sealer) {
    for value in ["", "postgres://user:pass@db/shop", "ünïcödé ✓", &"x".repeat(64 * 1024)] {
        let sealed = sealer.seal(value, "prj_1/DATABASE_URL");
        assert_eq!(sealer.open(&sealed, "prj_1/DATABASE_URL").unwrap(), value);
    }
}

pub fn never_keeps_the_value_in_the_clear(sealer: &impl Sealer) {
    let sealed = sealer.seal("sk_live_secret_value", "prj_1/STRIPE_KEY");
    let text = String::from_utf8_lossy(&sealed);
    assert!(!text.contains("sk_live_secret_value"), "the sealed bytes hold the value: {text}");
}

pub fn seals_the_same_value_differently_each_time(sealer: &impl Sealer) {
    assert_ne!(sealer.seal("same", "prj_1/KEY"), sealer.seal("same", "prj_1/KEY"));
}

pub fn refuses_to_open_under_another_context(sealer: &impl Sealer) {
    let sealed = sealer.seal("secret", "prj_1/KEY");
    assert!(sealer.open(&sealed, "prj_2/KEY").is_err(), "opened for another project");
    assert!(sealer.open(&sealed, "prj_1/OTHER").is_err(), "opened for another name");
}

pub fn refuses_to_open_what_was_changed(sealer: &impl Sealer) {
    let sealed = sealer.seal("secret", "prj_1/KEY");
    for i in 0..sealed.len() {
        let mut changed = sealed.clone();
        changed[i] ^= 0x01;
        assert!(sealer.open(&changed, "prj_1/KEY").is_err(), "opened with byte {i} changed");
    }
    assert!(sealer.open(&sealed[..sealed.len() - 1], "prj_1/KEY").is_err());
    assert!(sealer.open(&[], "prj_1/KEY").is_err());
}

#[macro_export]
macro_rules! sealer_contract {
    ($make:expr) => {
        mod sealer_contract {
            #[allow(unused_imports)]
            use super::*;

            #[test]
            fn opens_what_it_sealed() {
                $crate::sealer::opens_what_it_sealed(&$make);
            }

            #[test]
            fn never_keeps_the_value_in_the_clear() {
                $crate::sealer::never_keeps_the_value_in_the_clear(&$make);
            }

            #[test]
            fn seals_the_same_value_differently_each_time() {
                $crate::sealer::seals_the_same_value_differently_each_time(&$make);
            }

            #[test]
            fn refuses_to_open_under_another_context() {
                $crate::sealer::refuses_to_open_under_another_context(&$make);
            }

            #[test]
            fn refuses_to_open_what_was_changed() {
                $crate::sealer::refuses_to_open_what_was_changed(&$make);
            }
        }
    };
}
