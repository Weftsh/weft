use std::time::Duration;

use weft_adapter_fakes::{ManualClock, MemoryActivity, MemoryMailer, TestTokens};
use weft_domain::{Activity, Mail, TeamId};
use weft_ports::{AlertStore, Mailer, MailerError};
use weft_testkit::block_on;

use super::*;

const PUBLIC: &str = "https://weft.example";

fn team() -> TeamId {
    TeamId::parse("team_a").unwrap()
}

fn offline(clock: &ManualClock, what: &str) -> Activity {
    Activity {
        team: team(),
        at: clock.now(),
        by: "control plane".to_owned(),
        what: what.to_owned(),
        why: "its agent last called 3 minutes ago".to_owned(),
        done: true,
    }
}

struct World {
    store: MemoryActivity,
    mailer: MemoryMailer,
    tokens: TestTokens,
    clock: ManualClock,
}

impl World {
    fn new() -> Self {
        Self {
            store: MemoryActivity::default(),
            mailer: MemoryMailer::default(),
            tokens: TestTokens::default(),
            clock: ManualClock::at(1_000_000),
        }
    }

    fn alerts(&self) -> Alerts<'_, MemoryActivity, MemoryMailer, TestTokens, ManualClock> {
        Alerts {
            store: &self.store,
            mailer: Some(&self.mailer),
            tokens: &self.tokens,
            clock: &self.clock,
            public_url: PUBLIC,
        }
    }

    /// `address` named and confirmed through the link mailed to it; the confirmation mail forgotten.
    fn confirmed(&self, address: &str) {
        assert_eq!(block_on(self.alerts().add(&team(), address)).unwrap(), Named::Mailed);
        let token = link(&self.mailer.sent().pop().unwrap());
        assert!(block_on(self.alerts().confirm(&token)).unwrap().is_some());
        self.mailer.forget();
    }

    fn mailed(&self) -> Vec<(String, String)> {
        self.mailer.sent().into_iter().map(|mail| (mail.to.to_string(), mail.subject)).collect()
    }
}

/// The token in a confirmation mail's link.
fn link(mail: &Mail) -> String {
    let at = mail.text.find("/alerts/confirm?token=").unwrap();
    let rest = &mail.text[at + "/alerts/confirm?token=".len()..];
    rest.split_whitespace().next().unwrap().to_owned()
}

#[test]
fn mails_an_address_a_link_that_confirms_it_once() {
    let world = World::new();
    assert_eq!(block_on(world.alerts().add(&team(), " Ops@Example.com ")).unwrap(), Named::Mailed);
    let mail = world.mailer.sent().pop().unwrap();
    assert_eq!((mail.to.as_str(), mail.subject.as_str()), ("ops@example.com", "Confirm Weft alerts"));
    assert!(
        mail.text.contains("https://weft.example/alerts/confirm?token=wbt_test_token_000000\n"),
        "{}",
        mail.text
    );
    let token = link(&mail);
    let ops = EmailAddress::parse("ops@example.com").unwrap();
    assert_eq!(block_on(world.alerts().confirming(&token)).unwrap(), Some((team(), ops.clone())));
    assert_eq!(block_on(world.alerts().list(&team())).unwrap()[0].confirmed_at, None);
    assert_eq!(block_on(world.alerts().confirm(&token)).unwrap(), Some((team(), ops)));
    assert_eq!(block_on(world.alerts().confirm(&token)).unwrap(), None, "once");
    assert!(block_on(world.alerts().list(&team())).unwrap()[0].confirmed());
    assert_eq!(block_on(world.alerts().add(&team(), "ops@example.com")).unwrap(), Named::AlreadyConfirmed);
    assert_eq!(world.mailer.sent().len(), 1, "a confirmed address is sent no new link");
}

#[test]
fn refuses_what_is_not_an_address_and_a_control_plane_without_mail() {
    let world = World::new();
    let bad = block_on(world.alerts().add(&team(), "ops at example.com")).unwrap_err();
    assert!(matches!(bad, AlertsError::Address(_)), "{bad}");
    let without = Alerts::<_, MemoryMailer, _, _> {
        store: &world.store,
        mailer: None,
        tokens: &world.tokens,
        clock: &world.clock,
        public_url: PUBLIC,
    };
    assert_eq!(block_on(without.add(&team(), "ops@example.com")), Err(AlertsError::NoMail));
    assert!(block_on(without.list(&team())).unwrap().is_empty());
    assert_eq!(block_on(without.deliver()).unwrap(), Delivered::default());
}

#[test]
fn an_unsent_confirmation_says_so_and_another_can_be_sent() {
    let world = World::new();
    world.mailer.refuse_next();
    let error = block_on(world.alerts().add(&team(), "ops@example.com")).unwrap_err();
    assert!(
        error.to_string().starts_with("the confirmation mail to ops@example.com was not sent"),
        "{error}"
    );
    assert!(error.to_string().ends_with("again in 10 minutes to send another"), "it counts: {error}");
    world.clock.advance(Duration::from_secs(600));
    assert_eq!(block_on(world.alerts().add(&team(), "ops@example.com")).unwrap(), Named::Mailed);
}

/// A caller names somebody else's address over and over, removing it in between: a stranger's inbox filled by Weft.
#[test]
fn an_address_named_ten_times_in_a_row_is_mailed_once() {
    let world = World::new();
    for _ in 0..10 {
        let _ = block_on(world.alerts().add(&team(), "victim@example.com"));
        let _ = block_on(world.alerts().remove(&team(), "victim@example.com"));
    }
    assert_eq!(world.mailer.sent().len(), 1);
    let error = block_on(world.alerts().add(&team(), "victim@example.com")).unwrap_err();
    assert!(error.to_string().ends_with("name it again in 10 minutes"), "{error}");
}

/// The address was not "mailed lately", and saying so would tell of another team's asking what nobody did.
#[test]
fn a_team_out_of_confirmations_is_told_so_and_not_that_the_address_was_mailed() {
    let world = World::new();
    for n in 0..20 {
        let stranger = format!("stranger{n}@example.com");
        block_on(world.alerts().add(&team(), &stranger)).unwrap();
        block_on(world.alerts().remove(&team(), &stranger)).unwrap();
    }
    let error = block_on(world.alerts().add(&team(), "ops@example.com")).unwrap_err();
    assert_eq!(
        error.to_string(),
        "a team has 20 confirmation mails sent a day at most, and yours has: name ops@example.com in 24 hours"
    );
}

/// A relay that is down, or turns away one address.
struct Relay<'a> {
    mailer: &'a MemoryMailer,
    down: bool,
    refuses: &'a str,
}

impl Mailer for Relay<'_> {
    async fn send(&self, mail: &Mail) -> Result<(), MailerError> {
        if self.down {
            return Err(MailerError::Unavailable("connection refused".to_owned()));
        }
        if mail.to.as_str() == self.refuses {
            return Err(MailerError::Refused("550 no such user".to_owned()));
        }
        self.mailer.send(mail).await
    }
}

impl World {
    fn alerts_through<'a>(
        &'a self,
        relay: &'a Relay<'a>,
    ) -> Alerts<'a, MemoryActivity, Relay<'a>, TestTokens, ManualClock> {
        Alerts {
            store: &self.store,
            mailer: Some(relay),
            tokens: &self.tokens,
            clock: &self.clock,
            public_url: PUBLIC,
        }
    }
}

#[test]
fn a_confirmation_that_never_left_is_not_waited_for() {
    let world = World::new();
    let down = Relay { mailer: &world.mailer, down: true, refuses: "" };
    let error = block_on(world.alerts_through(&down).add(&team(), "ops@example.com")).unwrap_err();
    assert!(
        error.to_string().ends_with("`weft alerts add ops@example.com` again now to send another"),
        "{error}"
    );
    assert_eq!(block_on(world.alerts().add(&team(), "ops@example.com")).unwrap(), Named::Mailed);
}

#[test]
fn an_address_that_refuses_a_teams_digest_holds_up_no_other_teams_alerts() {
    let world = World::new();
    world.confirmed("full@example.com");
    let other = TeamId::parse("team_b").unwrap();
    block_on(world.alerts().add(&other, "dev@example.com")).unwrap();
    block_on(world.alerts().confirm(&link(&world.mailer.sent().pop().unwrap()))).unwrap();
    world.mailer.forget();
    let went_offline = |n| {
        block_on(world.store.record_alert(offline(&world.clock, &format!("srv_{n} went offline")))).unwrap();
    };
    (0..ALERTS_PER_BURST).for_each(went_offline);
    assert_eq!(block_on(world.alerts().deliver()).unwrap().sent, ALERTS_PER_BURST);
    world.mailer.forget();
    // Two past its burst: the digest is due with the first, and is not tried again with the second.
    (ALERTS_PER_BURST..ALERTS_PER_BURST + 2).for_each(went_offline);
    let theirs = Activity { team: other, ..offline(&world.clock, "srv_b went offline") };
    block_on(world.store.record_alert(theirs)).unwrap();
    let relay = Relay { mailer: &world.mailer, down: false, refuses: "full@example.com" };
    let delivered = block_on(world.alerts_through(&relay).deliver()).unwrap();
    assert_eq!((delivered.held, delivered.sent, delivered.retrying.len()), (2, 1, 1), "{delivered:?}");
    assert_eq!(world.mailed(), [("dev@example.com".to_owned(), "Weft: srv_b went offline".to_owned())]);
}

#[test]
fn mails_each_confirmed_address_once_and_none_that_waits() {
    let world = World::new();
    world.confirmed("ops@example.com");
    world.confirmed("dev@example.com");
    block_on(world.alerts().add(&team(), "late@example.com")).unwrap();
    world.mailer.forget();
    block_on(world.store.record_alert(offline(&world.clock, "srv_1 went offline"))).unwrap();
    let delivered = block_on(world.alerts().deliver()).unwrap();
    assert_eq!((delivered.mails, delivered.sent), (2, 1));
    let mut mailed = world.mailed();
    mailed.sort();
    let subject = "Weft: srv_1 went offline".to_owned();
    assert_eq!(
        mailed,
        [("dev@example.com".to_owned(), subject.clone()), ("ops@example.com".to_owned(), subject)]
    );
    world.clock.advance(Duration::from_secs(3600));
    assert_eq!(block_on(world.alerts().deliver()).unwrap(), Delivered::default());
    assert_eq!(world.mailer.sent().len(), 2);
}

#[test]
fn a_refused_mail_is_tried_again_later_and_the_others_are_not_mailed_twice() {
    let world = World::new();
    world.confirmed("ops@example.com");
    world.confirmed("dev@example.com");
    block_on(world.store.record_alert(offline(&world.clock, "srv_1 went offline"))).unwrap();
    world.mailer.refuse_next();
    let first = block_on(world.alerts().deliver()).unwrap();
    assert_eq!((first.mails, first.sent, first.retrying.len()), (1, 0, 1));
    let mailed_first = world.mailed()[0].0.clone();
    world.clock.advance(Duration::from_secs(59));
    assert_eq!(block_on(world.alerts().deliver()).unwrap(), Delivered::default(), "not before its minute");
    world.clock.advance(Duration::from_secs(1));
    let second = block_on(world.alerts().deliver()).unwrap();
    assert_eq!((second.mails, second.sent), (1, 1));
    let mailed = world.mailed();
    assert_eq!(mailed.len(), 2);
    assert_ne!(mailed[1].0, mailed_first, "the address mailed first is not mailed again");
}

#[test]
fn holds_alerts_past_the_teams_burst_cap_with_one_digest() {
    let world = World::new();
    world.confirmed("ops@example.com");
    for n in 0..=ALERTS_PER_BURST {
        block_on(world.store.record_alert(offline(&world.clock, &format!("srv_{n} went offline")))).unwrap();
    }
    let first = block_on(world.alerts().deliver()).unwrap();
    // Ten alert mails, then one digest as the eleventh is held.
    assert_eq!((first.mails, first.held), (ALERTS_PER_BURST + 1, 1));
    assert_eq!(
        block_on(world.alerts().deliver()).unwrap(),
        Delivered::default(),
        "a held alert is not mailed later in the same burst window"
    );
    let subjects: Vec<_> = world.mailer.sent().iter().map(|m| m.subject.clone()).collect();
    assert!(subjects.iter().any(|s| s.contains("further alerts held")), "digest mailed once: {subjects:?}");
}

#[test]
fn holds_alerts_past_the_teams_hourly_cap() {
    let world = World::new();
    world.confirmed("ops@example.com");
    // Space bursts so the hourly cap is what bites, not the fifteen-minute burst (decision 0197).
    for n in 0..ALERTS_PER_HOUR {
        block_on(world.store.record_alert(offline(&world.clock, &format!("srv_{n} went offline")))).unwrap();
        assert_eq!(block_on(world.alerts().deliver()).unwrap().mails, 1);
        if (n + 1) % ALERTS_PER_BURST == 0 {
            // Past the window's inclusive edge so the prior burst's mails drop out of `mails_since`.
            world.clock.advance(ALERT_BURST_WINDOW + Duration::from_secs(1));
        }
    }
    block_on(world.store.record_alert(offline(&world.clock, "srv_over went offline"))).unwrap();
    let over = block_on(world.alerts().deliver()).unwrap();
    assert_eq!((over.mails, over.held), (0, 1));
    assert_eq!(
        block_on(world.alerts().deliver()).unwrap(),
        Delivered::default(),
        "a held alert is not mailed later"
    );
}

#[test]
fn gives_up_an_alert_a_day_after_it_was_raised() {
    let world = World::new();
    world.confirmed("ops@example.com");
    block_on(world.store.record_alert(offline(&world.clock, "srv_1 went offline"))).unwrap();
    world.clock.advance(GIVE_UP_AFTER + Duration::from_secs(1));
    assert_eq!(block_on(world.alerts().deliver()).unwrap().gave_up, 1);
    assert!(world.mailer.sent().is_empty());
}

/// A relay that takes five minutes for each mail.
struct SlowRelay<'a> {
    mailer: &'a MemoryMailer,
    clock: &'a ManualClock,
}

impl Mailer for SlowRelay<'_> {
    async fn send(&self, mail: &Mail) -> Result<(), MailerError> {
        self.clock.advance(Duration::from_secs(300));
        self.mailer.send(mail).await
    }
}

#[test]
fn lets_go_of_an_alert_as_its_lease_runs_short_and_its_next_claim_mails_only_the_rest() {
    let world = World::new();
    for address in ["a@example.com", "b@example.com", "c@example.com"] {
        world.confirmed(address);
    }
    block_on(world.store.record_alert(offline(&world.clock, "srv_1 went offline"))).unwrap();
    let relay = SlowRelay { mailer: &world.mailer, clock: &world.clock };
    let slow = Alerts {
        store: &world.store,
        mailer: Some(&relay),
        tokens: &world.tokens,
        clock: &world.clock,
        public_url: PUBLIC,
    };
    // a at the claim, b five minutes in, and c would go with less than a minute of the lease left: let go of, and
    // claimed again once the lease has run out, when only c is still to be mailed.
    let delivered = block_on(slow.deliver()).unwrap();
    assert_eq!((delivered.mails, delivered.let_go, delivered.sent), (3, 1, 1));
    let mut to: Vec<String> = world.mailed().into_iter().map(|(to, _)| to).collect();
    to.sort();
    assert_eq!(to, ["a@example.com", "b@example.com", "c@example.com"], "each once");
}
