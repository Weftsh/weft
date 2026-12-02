//! The `CertificateAuthority` contract: `weft_testkit::certificate_authority_contract!(async make(), run)`,
//! where `make` gives `(authority, board)`: an authority that issues for `board.host`, checking its
//! challenges against what `board` answers.

use std::collections::BTreeMap;
use std::sync::Mutex;

use weft_ports::{CertError, CertificateAuthority, Http01};

/// Where a contract case answers challenges: it records what was put and removed, and can refuse.
#[derive(Debug, Default)]
pub struct ChallengeBoard {
    /// The host the authority will issue for.
    pub host: String,
    answers: Mutex<BTreeMap<String, String>>,
    put: Mutex<Vec<String>>,
    deaf: Mutex<bool>,
}

impl ChallengeBoard {
    pub fn for_host(host: &str) -> Self {
        Self { host: host.to_owned(), ..Self::default() }
    }

    /// From now on, nothing put is answered, as for a host whose DNS points elsewhere.
    pub fn stop_answering(&self) {
        *self.deaf.lock().unwrap() = true;
    }

    fn tokens_put(&self) -> Vec<String> {
        self.put.lock().unwrap().clone()
    }

    fn left_over(&self) -> usize {
        self.answers.lock().unwrap().len()
    }
}

impl Http01 for ChallengeBoard {
    fn put(&self, token: &str, key_authorization: &str) {
        self.put.lock().unwrap().push(token.to_owned());
        if !*self.deaf.lock().unwrap() {
            self.answers.lock().unwrap().insert(token.to_owned(), key_authorization.to_owned());
        }
    }

    fn remove(&self, token: &str) {
        self.answers.lock().unwrap().remove(token);
    }

    fn answer(&self, token: &str) -> Option<String> {
        self.answers.lock().unwrap().get(token).cloned()
    }
}

pub async fn issues_a_certificate_for_a_host_whose_challenge_is_answered(
    authority: &impl CertificateAuthority,
    board: &ChallengeBoard,
) {
    let issued = authority.issue(&board.host, board).await.unwrap();
    assert!(issued.chain_pem.contains("-----BEGIN CERTIFICATE-----"), "{}", issued.chain_pem);
    assert!(issued.key_pem.contains("PRIVATE KEY-----"));
    assert!(issued.not_after.as_millis() > 0);
    assert!(!board.tokens_put().is_empty(), "no challenge was answered");
}

pub async fn takes_its_challenges_down_once_done(
    authority: &impl CertificateAuthority,
    board: &ChallengeBoard,
) {
    authority.issue(&board.host, board).await.unwrap();
    assert_eq!(board.left_over(), 0, "a challenge was left up");
}

pub async fn refuses_a_host_whose_challenge_goes_unanswered(
    authority: &impl CertificateAuthority,
    board: &ChallengeBoard,
) {
    board.stop_answering();
    let refused = authority.issue(&board.host, board).await;
    assert!(matches!(refused, Err(CertError::Refused { .. })), "{refused:?}");
    assert_eq!(board.left_over(), 0, "a challenge was left up");
}

#[macro_export]
macro_rules! certificate_authority_contract {
    (async $make:expr, $run:path) => {
        mod certificate_authority_contract {
            #[allow(unused_imports)]
            use super::*;
            $crate::__certificate_authority_cases!($make, $run;
                issues_a_certificate_for_a_host_whose_challenge_is_answered,
                takes_its_challenges_down_once_done,
                refuses_a_host_whose_challenge_goes_unanswered);
        }
    };
}

#[doc(hidden)]
#[macro_export]
macro_rules! __certificate_authority_cases {
    ($make:expr, $run:path; $($case:ident),+) => {
        $(
            #[test]
            fn $case() {
                $run(async {
                    let (authority, board) = $make.await;
                    $crate::certificate_authority::$case(&authority, &board).await;
                });
            }
        )+
    };
}
