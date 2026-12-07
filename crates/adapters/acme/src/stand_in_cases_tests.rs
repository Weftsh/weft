//! What the contract does not hold the adapter to, against the stand-in: the account it keeps, when a certificate
//! runs out, and how it answers an authority that offers no check it can answer or cannot be reached.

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
