//! What the contract does not hold the adapter to, against the stand-in: the account it keeps, when a certificate
//! runs out, and how it answers an authority that offers no check it can answer or cannot be reached.

use std::time::Duration;

use weft_testkit::time_that_ran::Limit;

use super::*;

fn account_file(held: &Held) -> std::path::PathBuf {
    held.folder.path().join("account.json")
}

#[test]
fn keeps_its_account_for_the_next_certificate() {
    run(async {
        let (held, board) = make().await;
        held.issue(&board.host, &*board).await.unwrap();
        held.issue(&board.host, &*board).await.unwrap();
        // A restarted router reads the account it kept, rather than making another.
        let again = authority(&held.stand_in, &account_file(&held));
        again.issue(&board.host, &*board).await.unwrap();
        assert_eq!(held.stand_in.books.lock().unwrap().accounts.len(), 1);
    });
}

#[test]
fn makes_its_account_with_the_contact_it_was_given() {
    run(async {
        let (held, board) = make().await;
        let authority = authority(&held.stand_in, &account_file(&held)).with_contact("ops@shop.acme.test");
        authority.issue(&board.host, &*board).await.unwrap();
        let accounts = held.stand_in.books.lock().unwrap().accounts.clone();
        assert_eq!(accounts, [json!(["mailto:ops@shop.acme.test"])]);
    });
}

#[cfg(unix)]
#[test]
fn keeps_the_account_for_its_owner_alone() {
    use std::os::unix::fs::PermissionsExt;
    run(async {
        let (held, board) = make().await;
        held.issue(&board.host, &*board).await.unwrap();
        let mode = std::fs::metadata(account_file(&held)).unwrap().permissions().mode();
        assert_eq!(mode & 0o777, 0o600);
    });
}

#[test]
fn says_when_the_certificate_runs_out() {
    run(async {
        let (held, board) = make().await;
        let issued = held.issue(&board.host, &*board).await.unwrap();
        assert_eq!(issued.not_after, Timestamp::from_millis(ISSUED_UNTIL_SECONDS * 1000));
        let wildcard = held.issue_wildcard(&board.host, &*board).await.unwrap();
        assert_eq!(wildcard.not_after, Timestamp::from_millis(ISSUED_UNTIL_SECONDS * 1000));
    });
}

#[test]
fn refuses_a_host_the_authority_offers_no_http_check_for() {
    run(async {
        let (held, board) = held(&["dns-01"]);
        let refused = held.issue(&board.host, &*board).await;
        let Err(CertError::Refused { detail, .. }) = refused else { panic!("{refused:?}") };
        assert!(detail.contains("no HTTP-01 challenge"), "{detail}");
    });
}

#[test]
fn refuses_a_wildcard_the_authority_offers_no_dns_check_for() {
    run(async {
        let (held, board) = held(&["http-01"]);
        let refused = held.issue_wildcard(&board.host, &*board).await;
        let Err(CertError::Refused { host, detail }) = refused else { panic!("{refused:?}") };
        assert_eq!(host, "shop.acme.test");
        assert!(detail.contains("no DNS-01 challenge"), "{detail}");
    });
}

#[test]
fn an_authority_with_no_directory_there_is_unavailable() {
    run(async {
        let (held, board) = make().await;
        let shared = Arc::clone(&held.stand_in);
        let elsewhere = AcmeAuthority::new(&format!("{BASE}/elsewhere"), account_file(&held))
            .through(move || Box::new(Client(Arc::clone(&shared))));
        let refused = elsewhere.issue(&board.host, &*board).await;
        assert!(matches!(refused, Err(CertError::Unavailable(_))), "{refused:?}");
        assert!(held.stand_in.books.lock().unwrap().accounts.is_empty());
    });
}

#[test]
fn a_kept_account_it_cannot_read_is_unavailable_and_named() {
    run(async {
        let (held, board) = make().await;
        std::fs::write(account_file(&held), "not an account").unwrap();
        let refused = held.issue(&board.host, &*board).await;
        let Err(CertError::Unavailable(why)) = refused else { panic!("{refused:?}") };
        assert!(why.contains("account.json"), "{why}");
        // Nothing was made in its place: the file is the operator's to look at.
        assert!(held.stand_in.books.lock().unwrap().accounts.is_empty());
    });
}

#[test]
fn makes_a_new_account_when_the_one_it_kept_is_another_authoritys() {
    run(async {
        let (held, board) = make().await;
        let staging = r#"{"id":"https://staging.test/acct/1","key_pkcs8":"AAAA","directory":"https://staging.test/dir"}"#;
        std::fs::write(account_file(&held), staging).unwrap();
        held.issue(&board.host, &*board).await.unwrap();
        assert_eq!(held.stand_in.books.lock().unwrap().accounts.len(), 1);
        let kept = std::fs::read_to_string(account_file(&held)).unwrap();
        assert!(kept.contains(&format!("{BASE}/directory")), "the new account was not kept");
    });
}

/// Asks an authority that goes silent at `start` for a certificate, and then, once it speaks again, for the next name's.
fn is_given_up_on(start: &'static str, wildcard: bool) {
    run(async move {
        let (mut held, board) = make().await;
        let quick = Patience { first_look: Duration::from_millis(1), ..Patience::USUAL };
        let soon = Duration::from_millis(150);
        held.authority.patience = Patience { answer: soon, checks: soon, ..quick };
        *held.stand_in.silent_at.lock().unwrap() = Some(start);
        let asked = async {
            if wildcard {
                held.issue_wildcard(&board.host, &*board).await
            } else {
                held.issue(&board.host, &*board).await
            }
        };
        let asked = Limit::of(Duration::from_secs(10)).wait_for(asked).await.map(|issued| issued.map(drop));
        let Ok(Err(CertError::Unavailable(why))) = asked else { panic!("silent at {start}: {asked:?}") };
        assert!(why.contains("did not answer within"), "silent at {start}: {why}");
        assert_eq!(board.answer("token-0"), None, "silent at {start}: its answer was left up");
        let txt = board.txt("_acme-challenge.shop.acme.test");
        assert!(txt.is_empty(), "silent at {start}: its value was left published");

        *held.stand_in.silent_at.lock().unwrap() = None;
        held.authority.patience = quick;
        held.issue("next.acme.test", &*board).await.unwrap();
    });
}

/// One request it never answered held up every certificate on the server for good, and nothing said so.
#[test]
fn gives_up_on_an_authority_that_goes_silent_wherever_it_does() {
    std::thread::scope(|asked| {
        for start in
            ["/directory", "/account", "/order", "/authz", "/challenge", "/order/", "/finalize", "/cert"]
        {
            asked.spawn(move || is_given_up_on(start, false));
        }
        for start in ["/challenge", "/order/"] {
            asked.spawn(move || is_given_up_on(start, true));
        }
    });
}

/// DNS where each value asked for is published, but the word that it is never comes in time.
#[derive(Debug)]
struct Unheard(Arc<ChallengeBoard>);

impl Dns01 for Unheard {
    fn publish<'a>(
        &'a self,
        name: &'a str,
        value: &'a str,
    ) -> weft_ports::Publishing<'a, Result<(), CertError>> {
        Box::pin(async move {
            self.0.publish(name, value).await?;
            Err(CertError::Unavailable("given up on".to_owned()))
        })
    }

    fn take_back<'a>(&'a self, name: &'a str, value: &'a str) -> weft_ports::Publishing<'a, ()> {
        self.0.take_back(name, value)
    }
}

#[test]
fn takes_back_a_value_it_was_never_told_is_published() {
    run(async {
        let (held, board) = make().await;
        let refused = held.issue_wildcard(&board.host, &Unheard(Arc::clone(&board))).await;
        assert!(matches!(refused, Err(CertError::Unavailable(_))), "{refused:?}");
        assert!(board.txt("_acme-challenge.shop.acme.test").is_empty(), "its value was left published");
    });
}
