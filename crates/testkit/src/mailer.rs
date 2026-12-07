//! The `Mailer` contract: `weft_testkit::mailer_contract!((mailer, inbox))`, or `(async make(), run)`, where `inbox`
//! is what the mail server behind `mailer` took, as an [`Inbox`].

use weft_domain::{EmailAddress, Mail};
use weft_ports::{Mailer, MailerError};

/// What the mail server behind a mailer took, as each mail's address, subject and text (its lines ended with `\n`).
pub trait Inbox {
    /// Every mail taken so far, oldest first.
    fn delivered(&self) -> Vec<Mail>;
    /// The next mail is refused for good, as a server refuses an address it will not take.
    fn refuse_next(&self);
}

fn to(address: &str) -> EmailAddress {
    EmailAddress::parse(address).unwrap()
}

fn mail(address: &str, subject: &str, text: &str) -> Mail {
    Mail { to: to(address), subject: subject.to_owned(), text: text.to_owned() }
}

pub async fn delivers_a_mail_to_its_address_with_its_subject_and_text(
    mailer: &impl Mailer,
    inbox: &impl Inbox,
) {
    let sent = mail(
        "ops@example.com",
        "Weft: srv_1 went offline",
        "srv_1 went offline: its apps keep serving\n\nWhy: its agent has not called for 2 minutes\n",
    );
    mailer.send(&sent).await.unwrap();
    assert_eq!(inbox.delivered(), [sent]);
}

/// A subject and text in other alphabets, with a line that is only a full stop (which ends a mail's text in SMTP
/// unless the client doubles it), a line that starts `From `, and a line longer than a mail's line may be.
pub async fn delivers_a_subject_and_text_in_any_characters(mailer: &impl Mailer, inbox: &impl Inbox) {
    let long = "é".repeat(600);
    let sent = mail(
        "ops@example.com",
        "Weft: café’s production is down — 502 ✗",
        &format!("Größe: 日本語\n.\nFrom here on\n..\n{long}\nthe end\n"),
    );
    mailer.send(&sent).await.unwrap();
    assert_eq!(inbox.delivered(), [sent]);
}

pub async fn delivers_each_mail_to_its_own_address_alone(mailer: &impl Mailer, inbox: &impl Inbox) {
    let one = mail("ops@example.com", "Weft: one", "one\n");
    let two = mail("oncall@example.org", "Weft: two", "two\n");
    mailer.send(&one).await.unwrap();
    mailer.send(&two).await.unwrap();
    assert_eq!(inbox.delivered(), [one, two]);
}

pub async fn a_refused_mail_is_an_error_and_nothing_of_it_is_delivered(
    mailer: &impl Mailer,
    inbox: &impl Inbox,
) {
    inbox.refuse_next();
    let refused = mail("ops@example.com", "Weft: refused", "refused\n");
    let error = mailer.send(&refused).await.unwrap_err();
    assert!(matches!(error, MailerError::Refused(_)), "{error:?}");
    assert!(inbox.delivered().is_empty());
    let next = mail("ops@example.com", "Weft: next", "next\n");
    mailer.send(&next).await.unwrap();
    assert_eq!(inbox.delivered(), [next]);
}

#[macro_export]
macro_rules! mailer_contract {
    (async $make:expr, $run:path) => {
        mod mailer_contract {
            #[allow(unused_imports)]
            use super::*;
            $crate::__mailer_cases!(async $make, $run;
                delivers_a_mail_to_its_address_with_its_subject_and_text,
                delivers_a_subject_and_text_in_any_characters,
                delivers_each_mail_to_its_own_address_alone,
                a_refused_mail_is_an_error_and_nothing_of_it_is_delivered);
        }
    };
    ($make:expr) => {
        mod mailer_contract {
            #[allow(unused_imports)]
            use super::*;
            $crate::__mailer_cases!(sync $make;
                delivers_a_mail_to_its_address_with_its_subject_and_text,
                delivers_a_subject_and_text_in_any_characters,
                delivers_each_mail_to_its_own_address_alone,
                a_refused_mail_is_an_error_and_nothing_of_it_is_delivered);
        }
    };
}

/// Each case with the mailer and its inbox, which the shared `__contract_cases!` (one store each) cannot pass.
#[doc(hidden)]
#[macro_export]
macro_rules! __mailer_cases {
    (sync $make:expr; $($case:ident),+) => {
        $(
            #[test]
            fn $case() {
                let (mailer, inbox) = $make;
                $crate::block_on($crate::mailer::$case(&mailer, &inbox));
            }
        )+
    };
    (async $make:expr, $run:path; $($case:ident),+) => {
        $(
            #[test]
            fn $case() {
                $run(async {
                    let (mailer, inbox) = $make.await;
                    $crate::mailer::$case(&mailer, &inbox).await;
                });
            }
        )+
    };
}
