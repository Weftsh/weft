//! `reviewer.rs`'s tests: who is the reviewer, what a guess costs, and what a digest is made of.

use std::sync::{Mutex, mpsc};

use tokio::sync::mpsc::{UnboundedReceiver, UnboundedSender, unbounded_channel};
use weft_adapter_fakes::TestPasswords;
use weft_ports::NotADigest;

use super::*;
use crate::state::AlsoLetIn;

const EMAIL: &str = "Reviewer@Example.com";
const PASSWORD: &str = "a password of the reviewer's";

fn reviewer(passwords: Arc<dyn Passwords>) -> Reviewer {
    let digest = passwords.digest(PASSWORD).unwrap();
    Reviewer::of(&ReviewerSettings { email: EMAIL.to_owned(), digest }, passwords)
}

#[tokio::test]
async fn is_the_reviewer_only_with_both_right_whatever_the_emails_case() {
    let reviewer = reviewer(Arc::new(TestPasswords::default()));
    for (email, password, is) in [
        (EMAIL, PASSWORD, true),
        ("rEVIEWER@eXAMPLE.COM", PASSWORD, true),
        (EMAIL, "A password of the reviewer's", false),
        ("somebody@example.com", PASSWORD, false),
        ("somebody@example.com", "a guess", false),
        ("", "", false),
    ] {
        assert_eq!(reviewer.is(email, password).await, Ok(is), "{email} {password}");
    }
}

#[tokio::test]
async fn a_wrong_email_costs_the_check_a_wrong_password_does() {
    let passwords = Arc::new(TestPasswords::default());
    let reviewer = reviewer(passwords.clone());
    for (n, (email, password)) in
        [(EMAIL, "a guess"), ("somebody@example.com", PASSWORD), ("", "a guess")].into_iter().enumerate()
    {
        assert_eq!(reviewer.is(email, password).await, Ok(false));
        assert_eq!(passwords.checks(), n + 1, "{email} {password}");
    }
}

#[tokio::test]
async fn a_password_over_256_bytes_is_refused_unchecked() {
    let passwords = Arc::new(TestPasswords::default());
    let reviewer = reviewer(passwords.clone());
    // Bytes, not characters: 128 of two bytes each are looked at, and one byte more is not.
    let longest = "é".repeat(128);
    assert_eq!(reviewer.is(EMAIL, &format!("{longest}x")).await, Ok(false));
    assert_eq!(passwords.checks(), 0);
    assert_eq!(reviewer.is(EMAIL, &longest).await, Ok(false));
    assert_eq!(passwords.checks(), 1);
}

/// Each check says that it began, and ends when it is let go.
struct Held {
    fake: TestPasswords,
    began: UnboundedSender<()>,
    let_go: Mutex<mpsc::Receiver<()>>,
}

impl Passwords for Held {
    fn digest(&self, password: &str) -> Result<PasswordDigest, NoDigest> {
        self.fake.digest(password)
    }

    fn read(&self, text: &str) -> Result<PasswordDigest, NotADigest> {
        self.fake.read(text)
    }

    fn is(&self, password: &str, digest: &PasswordDigest) -> bool {
        self.began.send(()).ok();
        self.let_go.lock().unwrap().recv().ok();
        self.fake.is(password, digest)
    }
}

fn held() -> (Arc<Reviewer>, UnboundedReceiver<()>, mpsc::Sender<()>) {
    let (began, begun) = unbounded_channel();
    let (go, let_go) = mpsc::channel();
    let held = Held { fake: TestPasswords::default(), began, let_go: Mutex::new(let_go) };
    (Arc::new(reviewer(Arc::new(held))), begun, go)
}

fn asks(reviewer: &Arc<Reviewer>) -> tokio::task::JoinHandle<Result<bool, TryAgain>> {
    let reviewer = Arc::clone(reviewer);
    tokio::spawn(async move { reviewer.is(EMAIL, PASSWORD).await })
}

/// It is told to try again, and no check of its own began.
async fn is_told_to_try_again(
    asked: tokio::task::JoinHandle<Result<bool, TryAgain>>,
    begun: &mut UnboundedReceiver<()>,
) {
    tokio::select! {
        told = asked => assert_eq!(told.unwrap(), Err(TryAgain)),
        _ = begun.recv() => panic!("a third check began beside the two"),
    }
}

/// All on one async thread, which a check held on it would stop for good.
#[tokio::test(start_paused = true)]
async fn checks_two_at_once_and_tells_a_third_to_try_again_after_two_seconds() {
    let (reviewer, mut begun, go) = held();
    let (one, two) = (asks(&reviewer), asks(&reviewer));
    begun.recv().await.unwrap();
    begun.recv().await.unwrap();
    let third = asks(&reviewer);
    tokio::task::yield_now().await;
    tokio::time::advance(Duration::from_millis(1_900)).await;
    assert!(!third.is_finished(), "told before two seconds were over");
    tokio::time::advance(Duration::from_millis(200)).await;
    is_told_to_try_again(third, &mut begun).await;

    let waits = asks(&reviewer);
    for _ in 0..3 {
        go.send(()).unwrap();
    }
    for asked in [one, two, waits] {
        assert_eq!(asked.await.unwrap(), Ok(true));
    }
}

#[tokio::test(start_paused = true)]
async fn a_check_whose_caller_is_gone_keeps_its_turn_until_it_ends() {
    let (reviewer, mut begun, go) = held();
    for _ in 0..2 {
        let gone = asks(&reviewer);
        begun.recv().await.unwrap();
        gone.abort();
        assert!(gone.await.unwrap_err().is_cancelled());
    }
    let third = asks(&reviewer);
    tokio::task::yield_now().await;
    tokio::time::advance(PATIENCE).await;
    is_told_to_try_again(third, &mut begun).await;
    for _ in 0..3 {
        go.send(()).unwrap();
    }
    assert_eq!(asks(&reviewer).await.unwrap(), Ok(true));
}

#[test]
fn names_its_digest_by_a_short_id_that_changes_with_it() {
    let passwords = Arc::new(TestPasswords::default());
    let digest = passwords.digest(PASSWORD).unwrap();
    let of = |digest: &PasswordDigest| {
        let settings = ReviewerSettings { email: EMAIL.to_owned(), digest: digest.clone() };
        Reviewer::of(&settings, passwords.clone()).digest_id()
    };
    let id = of(&digest);
    assert_eq!(id, of(&digest));
    assert!(id.len() == 16 && id.bytes().all(|b| b.is_ascii_hexdigit()), "{id}");
    assert!(!digest.as_str().contains(&id));
    // The same password with a new salt is another setting.
    assert_ne!(id, of(&passwords.digest(PASSWORD).unwrap()));
}

#[test]
fn digests_the_first_line_of_what_it_reads_without_its_end() {
    let passwords = TestPasswords::default();
    for input in [
        format!("{PASSWORD}\n"),
        format!("{PASSWORD}\r\n"),
        PASSWORD.to_owned(),
        format!("{PASSWORD}\nanother line\n"),
    ] {
        let digest = digest_password(input.as_bytes(), &passwords).unwrap();
        assert!(passwords.is(PASSWORD, &digest), "{input:?}");
    }
    // A space is a character of the password like any other.
    let spaced = digest_password(format!(" {PASSWORD} \n").as_bytes(), &passwords).unwrap();
    assert!(passwords.is(&format!(" {PASSWORD} "), &spaced));
}

#[test]
fn digests_no_password_that_is_too_short_or_that_no_sign_in_would_take() {
    let refused =
        |input: &[u8]| digest_password(input, &TestPasswords::default()).err().map(|e| e.to_string());
    let (short, long) = (DigestRefused::Short.to_string(), DigestRefused::Long.to_string());
    // Characters, not bytes: 15 of two bytes each are still too few.
    for input in ["", "\n", "fifteen letters\n", &"é".repeat(15)] {
        assert_eq!(refused(input.as_bytes()), Some(short.clone()), "{input:?}");
    }
    assert_eq!(refused("sixteen letters.\n".as_bytes()), None);
    for end in ["", "\n", "\r\n"] {
        assert_eq!(refused(format!("{}{end}", "x".repeat(256)).as_bytes()), None, "{end:?}");
        assert_eq!(refused(format!("{}{end}", "x".repeat(257)).as_bytes()), Some(long.clone()), "{end:?}");
    }
    assert_eq!(refused("x".repeat(100_000).as_bytes()), Some(long));
    assert_eq!(refused(&[0xff; 20]), Some(DigestRefused::NotText.to_string()));
}

#[test]
fn the_state_lets_in_whom_the_operator_set_and_prints_nothing_of_them() {
    let digest = digest_password(PASSWORD.as_bytes(), &Argon2id).unwrap();
    let (token, agents) = ("t".repeat(32), "a".repeat(32));
    let let_in = |more: &[(&str, &str)]| {
        let set = [&[("WEFT_TOKEN", &*token), ("WEFT_AGENT_TOKEN", &agents)], more].concat();
        let get = |key: &str| set.iter().find(|(name, _)| *name == key).map(|(_, value)| (*value).to_owned());
        AlsoLetIn::by(&Config::from_env(get).unwrap())
    };
    let both = [("WEFT_DEMO_REVIEWER_EMAIL", EMAIL), ("WEFT_DEMO_REVIEWER_DIGEST", digest.as_str())];
    let set = let_in(&both);
    assert_eq!(set.agent_token.as_ref(), Some(&agents));
    let of = ReviewerSettings { email: EMAIL.to_owned(), digest: digest.clone() };
    let id = Reviewer::of(&of, Arc::new(Argon2id)).digest_id();
    assert_eq!(set.reviewer.as_ref().map(|reviewer| reviewer.digest_id()), Some(id));
    assert_eq!(format!("{set:?}"), "AlsoLetIn(<hidden>)");
    assert!(let_in(&[]).reviewer.is_none());
}
