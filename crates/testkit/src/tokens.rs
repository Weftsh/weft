//! The `Tokens` contract: `weft_testkit::tokens_contract!(make())`.

use std::collections::BTreeSet;

use weft_ports::Tokens;

pub fn issues_a_new_token_each_time(tokens: &impl Tokens) {
    let issued: BTreeSet<String> = (0..100).map(|_| tokens.issue()).collect();
    assert_eq!(issued.len(), 100);
    assert!(issued.iter().all(|t| t.len() >= 20 && t.chars().all(|c| c.is_ascii_graphic())));
}

pub fn digests_the_same_token_the_same_way_and_never_shows_it(tokens: &impl Tokens) {
    let (a, b) = (tokens.issue(), tokens.issue());
    assert_eq!(tokens.digest(&a), tokens.digest(&a));
    assert_ne!(tokens.digest(&a), tokens.digest(&b));
    assert!(!tokens.digest(&a).contains(&a));
}

#[macro_export]
macro_rules! tokens_contract {
    ($make:expr) => {
        mod tokens_contract {
            #[allow(unused_imports)]
            use super::*;

            #[test]
            fn issues_a_new_token_each_time() {
                $crate::tokens::issues_a_new_token_each_time(&$make);
            }

            #[test]
            fn digests_the_same_token_the_same_way_and_never_shows_it() {
                $crate::tokens::digests_the_same_token_the_same_way_and_never_shows_it(&$make);
            }
        }
    };
}
