//! `alerts.feature` (decision 0100): the control plane mailing alerts through a mail server in memory, its pass run
//! once when the scenario says, in place of its half-minute loop, and a confirmation link opened by a browser.

use cucumber::{given, then, when};
use weft_adapter_fakes::MemoryMailer;
use weft_domain::Mail;

use super::projects::{start_control_plane, weft};
use crate::browser::{Browser, Page};
use crate::world::{TOKEN, Weft};

/// The mail server in memory, how many of its mails to each address the scenario has seen so far, and the page a
/// link in one opened.
#[derive(Debug, Default)]
pub(crate) struct Mailbox {
    pub(crate) mailer: MemoryMailer,
    seen: std::collections::BTreeMap<String, usize>,
    page: Option<Page>,
}

impl Mailbox {
    /// Every mail sent to `to` so far.
    fn to(&self, to: &str) -> Vec<Mail> {
        self.mailer.sent().into_iter().filter(|mail| mail.to.as_str() == to).collect()
    }

    /// The mails to `to` the scenario has not seen yet, now seen.
    fn new_to(&mut self, to: &str) -> Vec<Mail> {
        let all = self.to(to);
        let seen = self.seen.insert(to.to_owned(), all.len()).unwrap_or(0);
        all.into_iter().skip(seen).collect()
    }
}

fn mailbox(world: &mut Weft) -> &mut Mailbox {
    world.mail.as_mut().expect("the control plane sends no mail")
}

#[given("the control plane is running and sends mail")]
async fn the_control_plane_sends_mail(world: &mut Weft) {
    world.mail = Some(Mailbox::default());
    start_control_plane(world, false, false).await;
}

#[given("the control plane is running without mail")]
async fn the_control_plane_sends_no_mail(world: &mut Weft) {
    world.mail = None;
    start_control_plane(world, false, false).await;
}

#[given("the mail server refuses the next mail")]
fn the_mail_server_refuses(world: &mut Weft) {
    mailbox(world).mailer.refuse_next();
}

#[given("Weft sent its alerts")]
#[when("Weft sends its alerts")]
async fn weft_sends_its_alerts(world: &mut Weft) {
    let state = world.control_plane.as_ref().expect("the control plane is not running");
    weft_control_plane::alerts::send(state).await.expect("Weft could not send its alerts");
}

/// The confirmation link in the newest mail to `to`, on the control plane's own address.
fn link_to(world: &mut Weft, to: &str) -> String {
    let mail = mailbox(world).to(to).into_iter().rev().find(|mail| mail.subject == "Confirm Weft alerts");
    let text = mail.unwrap_or_else(|| panic!("{to} was mailed no confirmation link")).text;
    let at = text.find("http").expect("the confirmation mail holds no link");
    let link: String = text[at..].chars().take_while(|c| !c.is_whitespace()).collect();
    assert!(link.contains("/alerts/confirm?token="), "not a confirmation link: {link}");
    link
}

async fn open(link: String) -> Page {
    tokio::task::spawn_blocking(move || Browser::new().arrive(&link)).await.unwrap()
}

/// Presses Confirm on `page`: its form's hidden token sent where the form says.
async fn press_confirm(world: &Weft, page: &Page) -> Page {
    let field = |name: &str| {
        let marker = format!("name=\"{name}\" value=\"");
        page.body
            .split_once(&marker)
            .and_then(|(_, rest)| rest.split_once('"'))
            .map(|(value, _)| value.to_owned())
    };
    let token = field("token").expect("the page has no form to confirm with");
    assert!(page.body.contains("action=\"/alerts/confirm\""), "{}", page.body);
    let url = format!("{}/alerts/confirm", world.api.as_ref().expect("the control plane is not running"));
    let form = format!("token={token}");
    tokio::task::spawn_blocking(move || Browser::new().submit(&url, &form)).await.unwrap()
}

#[given(regex = r"^(\S+@\S+) confirmed Weft's alerts$")]
async fn confirmed(world: &mut Weft, address: String) {
    let added = weft(world, &format!("weft alerts add {address}"), TOKEN).await;
    assert_eq!(added.code, 0, "{added:?}");
    let page = open(link_to(world, &address)).await;
    let confirmed = press_confirm(world, &page).await;
    assert_eq!(confirmed.status, 200, "{}", confirmed.body);
    mailbox(world).new_to(&address);
}

#[when(regex = r"^the link mailed to (\S+@\S+) is opened$")]
async fn the_link_is_opened(world: &mut Weft, address: String) {
    let page = open(link_to(world, &address)).await;
    mailbox(world).page = Some(page);
}

#[then(regex = r"^the page asks to confirm alerts for (\S+@\S+)$")]
fn the_page_asks(world: &mut Weft, address: String) {
    let page = mailbox(world).page.as_ref().expect("no link was opened");
    assert_eq!(page.status, 200, "{}", page.body);
    assert!(page.body.contains(&format!("<strong>{address}</strong>")), "{}", page.body);
    assert!(page.body.contains("<button type=\"submit\">Confirm</button>"), "{}", page.body);
}

#[when("Confirm is pressed on it")]
async fn confirm_is_pressed(world: &mut Weft) {
    let page = mailbox(world).page.take().expect("no link was opened");
    let confirmed = press_confirm(world, &page).await;
    assert_eq!(confirmed.status, 200, "{}", confirmed.body);
    mailbox(world).page = Some(confirmed);
}

#[then(regex = r#"^`weft alerts` shows "([^"]+)" (waiting for confirmation|confirmed)$"#)]
async fn weft_alerts_shows(world: &mut Weft, address: String, state: String) {
    let outcome = weft(world, "weft alerts", TOKEN).await;
    assert_eq!(outcome.code, 0, "{outcome:?}");
    let line = outcome.stdout.lines().find(|line| line.starts_with(&format!("{address} ")));
    let line = line.unwrap_or_else(|| panic!("{address} is not listed:\n{}", outcome.stdout));
    let shown = line.trim_start_matches(&address).trim_start();
    assert!(shown.starts_with(&state), "{address} is not {state}: {line}");
}

#[then(regex = r#"^(\S+@\S+) was mailed "([^"]+)" with a link$"#)]
fn was_mailed_with_a_link(world: &mut Weft, address: String, subject: String) {
    let new = mailbox(world).new_to(&address);
    assert_eq!(new.len(), 1, "{address} was mailed {new:?}");
    assert_eq!(new[0].subject, subject);
    assert!(new[0].text.contains("/alerts/confirm?token="), "{}", new[0].text);
}

#[then(regex = r#"^(\S+@\S+) was mailed once "([^"]+)"$"#)]
fn was_mailed_once(world: &mut Weft, address: String, subject: String) {
    let new = mailbox(world).new_to(&address);
    let subjects: Vec<&str> = new.iter().map(|mail| mail.subject.as_str()).collect();
    assert_eq!(subjects, [subject.as_str()], "{address} was mailed {new:?}");
    let all = mailbox(world).to(&address);
    assert_eq!(all.iter().filter(|mail| mail.subject == subject).count(), 1, "{subject:?} more than once");
}

#[then(regex = r"^(\S+@\S+) was mailed nothing more$")]
fn was_mailed_nothing_more(world: &mut Weft, address: String) {
    let new = mailbox(world).new_to(&address);
    assert!(new.is_empty(), "{address} was mailed {new:?}");
}
