use std::future::Future;

use weft_testkit::mailer::Inbox;

use super::*;
use crate::stand_in::{PASSWORD, Security, StandIn, USER};

fn run(test: impl Future<Output = ()>) {
    tokio::runtime::Builder::new_current_thread().enable_all().build().unwrap().block_on(test);
}

fn from() -> EmailAddress {
    EmailAddress::parse("alerts@weft.example").unwrap()
}

/// The stand-in's user and password, as a URL holds them.
fn userinfo(password: &str) -> String {
    let encoded: String = password
        .bytes()
        .map(|b| if b.is_ascii_alphanumeric() { char::from(b).to_string() } else { format!("%{b:02X}") })
        .collect();
    format!("{USER}:{encoded}")
}

fn mailer(scheme: &str, password: &str, server: &StandIn, trusted: bool) -> SmtpMailer {
    let url = format!("{scheme}://{}@127.0.0.1:{}", userinfo(password), server.port);
    let roots = trusted.then_some(server.authority_pem.as_bytes());
    SmtpMailer::new(&url, &from(), roots).unwrap()
}

async fn smtps() -> (SmtpMailer, StandIn) {
    let server = StandIn::start(Security::Implicit).await;
    (mailer("smtps", PASSWORD, &server, true), server)
}

async fn starttls() -> (SmtpMailer, StandIn) {
    let server = StandIn::start(Security::StartTls).await;
    (mailer("smtp", PASSWORD, &server, true), server)
}

weft_testkit::mailer_contract!(async smtps(), run);

mod over_starttls {
    use super::*;

    weft_testkit::mailer_contract!(async starttls(), run);
}

fn ping() -> Mail {
    Mail {
        to: EmailAddress::parse("ops@example.com").unwrap(),
        subject: "Weft: ping".to_owned(),
        text: "ping\n".to_owned(),
    }
}

#[test]
fn never_sends_in_the_clear_to_a_server_that_offers_no_starttls() {
    run(async {
        let server = StandIn::start(Security::Clear).await;
        let error = mailer("smtp", PASSWORD, &server, true).send(&ping()).await.unwrap_err();
        assert!(error.to_string().contains("STARTTLS"), "{error}");
        assert!(server.delivered().is_empty());
    });
}

#[test]
fn refuses_a_server_whose_certificate_no_trusted_authority_signed() {
    run(async {
        let server = StandIn::start(Security::Implicit).await;
        let error = mailer("smtps", PASSWORD, &server, false).send(&ping()).await.unwrap_err();
        assert!(matches!(error, MailerError::Unavailable(_)), "{error:?}");
        assert!(error.to_string().contains(&format!("127.0.0.1:{}", server.port)), "{error}");
        assert!(server.delivered().is_empty());
    });
}

#[test]
fn a_password_the_server_refuses_is_refused_and_never_shown() {
    run(async {
        let server = StandIn::start(Security::Implicit).await;
        let wrong = "not-the-password-4c1f";
        let mailer = mailer("smtps", wrong, &server, true);
        let error = mailer.send(&ping()).await.unwrap_err();
        assert!(matches!(error, MailerError::Refused(_)), "{error:?}");
        assert!(!format!("{error} {error:?}").contains(wrong), "{error:?}");
        assert!(server.delivered().is_empty());
    });
}

#[test]
fn never_shows_the_password_in_debug_output() {
    run(async {
        let (mailer, server) = smtps().await;
        let shown = format!("{mailer:?}");
        assert_eq!(
            shown,
            format!(
                "SmtpMailer {{ relay: \"127.0.0.1:{}\", from: \"alerts@weft.example\", .. }}",
                server.port
            )
        );
        assert!(!shown.contains(PASSWORD), "{shown}");
    });
}

#[test]
fn takes_only_a_url_that_names_a_host_with_tls() {
    let refused = |url: &str| SmtpMailer::new(url, &from(), None).unwrap_err();
    assert_eq!(refused("http://mail.example:25"), SmtpSettingsError::Scheme);
    assert_eq!(refused("smtp+insecure://mail.example"), SmtpSettingsError::Scheme);
    assert_eq!(refused("mail.example:587"), SmtpSettingsError::Scheme);
    assert_eq!(refused("not a url"), SmtpSettingsError::NotAUrl);
    assert_eq!(refused("smtps://"), SmtpSettingsError::NoHost);
    assert!(matches!(
        SmtpMailer::new("smtps://mail.example", &from(), Some(b"not a certificate")),
        Err(SmtpSettingsError::Roots(_))
    ));
    let error = refused("ftp://weft:secret-password@mail.example");
    assert!(!format!("{error} {error:?}").contains("secret-password"), "{error:?}");
}

#[test]
fn reads_a_user_and_password_as_they_were_before_the_url_encoded_them() {
    assert_eq!(percent_decoded("p%40ss%3Aw%2Frd%25%20x"), "p@ss:w/rd% x");
    assert_eq!(percent_decoded("plain"), "plain");
    assert_eq!(percent_decoded("50%"), "50%");
}

#[test]
fn gives_each_mail_an_id_of_its_own_at_the_senders_domain() {
    let (one, two) = (message_id("weft.example"), message_id("weft.example"));
    assert_ne!(one, two);
    assert!(one.starts_with('<') && one.ends_with("@weft.example>"), "{one}");
}
