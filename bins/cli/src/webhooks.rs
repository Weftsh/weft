//! `weft webhooks` (decision 0209): the team's outbound Standard Webhooks. The signing secret is printed once,
//! when a webhook is created and when it is rotated.

use clap::{Args, Subcommand};
use weft_contracts::{
    ApiError, CreateWebhook, TestWebhook, UpdateWebhook, WebhookCreated, WebhookDeleted, WebhookDeliveryView,
    WebhookSecretRotated, WebhookTested, WebhookView,
};

use crate::Done;
use crate::client::{Client, segment};

/// `weft webhooks`: lists the team's outbound webhooks, or names one command.
#[derive(Debug, Args)]
pub struct WebhooksArgs {
    #[command(subcommand)]
    pub command: Option<WebhooksCommand>,
}

#[derive(Debug, Subcommand)]
pub enum WebhooksCommand {
    /// Name an HTTPS address that receives Standard Webhooks. The signing secret is shown once
    Create {
        /// The HTTPS address to POST events to
        #[arg(long)]
        url: String,
        /// An event type, repeated for each one: deploy.started, deploy.succeeded, deploy.failed, server.offline,
        /// server.hygiene_alert
        #[arg(long = "event", required = true)]
        event: Vec<String>,
    },
    /// Show one webhook. The signing secret is not shown
    Show {
        /// The webhook's id, from `weft webhooks`
        id: String,
    },
    /// Change a webhook's address, events or whether it is on. A flag left out stays as it is
    Update {
        /// The webhook's id, from `weft webhooks`
        id: String,
        /// The HTTPS address to POST events to
        #[arg(long)]
        url: Option<String>,
        /// An event type, repeated: replaces the events the webhook receives
        #[arg(long = "event")]
        event: Vec<String>,
        /// Whether the webhook receives events: on or off
        #[arg(long, value_name = "on|off")]
        enabled: Option<String>,
    },
    /// Remove a webhook. Deliveries already queued are not sent
    Delete {
        /// The webhook's id, from `weft webhooks`
        id: String,
    },
    /// Replace the signing secret. The new one is shown once, and the previous one stops working
    Rotate {
        /// The webhook's id, from `weft webhooks`
        id: String,
    },
    /// Queue a test delivery. It is of the first event the webhook asked for when --event is left out
    Test {
        /// The webhook's id, from `weft webhooks`
        id: String,
        /// The event to send
        #[arg(long)]
        event: Option<String>,
    },
    /// List a webhook's recent deliveries, newest first
    Deliveries {
        /// The webhook's id, from `weft webhooks`
        id: String,
    },
}

/// What `weft webhooks` did.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) enum WebhooksDone {
    Listed(Vec<WebhookView>),
    Created(WebhookCreated),
    Shown(WebhookView),
    Updated(WebhookView),
    Deleted(WebhookDeleted),
    Rotated(WebhookSecretRotated),
    Tested(WebhookTested),
    Deliveries(Vec<WebhookDeliveryView>),
}

pub(crate) fn execute(client: &Client, command: Option<WebhooksCommand>) -> Result<Done, ApiError> {
    let done = match command {
        None => WebhooksDone::Listed(client.get("/v1/hooks")?),
        Some(WebhooksCommand::Create { url, event }) => {
            WebhooksDone::Created(client.post("/v1/hooks", &CreateWebhook { url, events: event })?)
        }
        Some(WebhooksCommand::Show { id }) => WebhooksDone::Shown(client.get(&hook(&id))?),
        Some(WebhooksCommand::Update { id, url, event, enabled }) => {
            let body = UpdateWebhook { url, events: (!event.is_empty()).then_some(event), enabled };
            WebhooksDone::Updated(client.put(&hook(&id), &body)?)
        }
        Some(WebhooksCommand::Delete { id }) => WebhooksDone::Deleted(client.delete(&hook(&id))?),
        Some(WebhooksCommand::Rotate { id }) => {
            WebhooksDone::Rotated(client.post(&format!("{}/rotate", hook(&id)), &serde_json::json!({}))?)
        }
        Some(WebhooksCommand::Test { id, event }) => {
            WebhooksDone::Tested(client.post(&format!("{}/test", hook(&id)), &TestWebhook { event })?)
        }
        Some(WebhooksCommand::Deliveries { id }) => {
            WebhooksDone::Deliveries(client.get(&format!("{}/deliveries", hook(&id)))?)
        }
    };
    Ok(Done::Webhooks(done))
}

fn hook(id: &str) -> String {
    format!("/v1/hooks/{}", segment(id))
}

pub(crate) fn json(done: &WebhooksDone) -> serde_json::Result<String> {
    match done {
        WebhooksDone::Listed(list) => serde_json::to_string_pretty(list),
        WebhooksDone::Created(created) => serde_json::to_string_pretty(created),
        WebhooksDone::Shown(view) | WebhooksDone::Updated(view) => serde_json::to_string_pretty(view),
        WebhooksDone::Deleted(deleted) => serde_json::to_string_pretty(deleted),
        WebhooksDone::Rotated(rotated) => serde_json::to_string_pretty(rotated),
        WebhooksDone::Tested(tested) => serde_json::to_string_pretty(tested),
        WebhooksDone::Deliveries(list) => serde_json::to_string_pretty(list),
    }
}

pub(crate) fn text(done: &WebhooksDone, now_ms: u64) -> String {
    match done {
        WebhooksDone::Listed(list) if list.is_empty() => {
            "No webhooks yet. Name one with `weft webhooks create --url https://… --event deploy.succeeded`."
                .to_owned()
        }
        WebhooksDone::Listed(list) => {
            list.iter().map(|view| line(view, now_ms)).collect::<Vec<_>>().join("\n")
        }
        WebhooksDone::Created(created) => format!(
            "Created {id} for {url}.\n\
             Events: {events}\n\
             Signing secret (shown once): {secret}\n\
             It is shown only now. Rotate it with `weft webhooks rotate {id}`.",
            id = created.id,
            url = created.url,
            events = created.events.join(", "),
            secret = created.secret,
        ),
        WebhooksDone::Shown(view) | WebhooksDone::Updated(view) => line(view, now_ms),
        WebhooksDone::Deleted(WebhookDeleted { id, deleted: true }) => format!("Deleted {id}."),
        WebhooksDone::Deleted(WebhookDeleted { id, deleted: false }) => {
            format!("No webhook {id}: nothing changed.")
        }
        WebhooksDone::Rotated(rotated) => format!(
            "Rotated the signing secret for {id}. The previous secret stops working.\n\
             Signing secret (shown once): {secret}",
            id = rotated.id,
            secret = rotated.secret,
        ),
        WebhooksDone::Tested(tested) => {
            format!("Queued a {event} delivery for {id}.", event = tested.event, id = tested.id)
        }
        WebhooksDone::Deliveries(list) if list.is_empty() => "No deliveries yet.".to_owned(),
        WebhooksDone::Deliveries(list) => list.iter().map(delivery_line).collect::<Vec<_>>().join("\n"),
    }
}

/// One webhook, and under it when an event was last left out, where one was.
fn line(view: &WebhookView, now_ms: u64) -> String {
    let enabled = if view.enabled { "on" } else { "off" };
    let said = format!("{}  {}  {}  {enabled}", view.id, view.url, view.events.join(", "));
    let Some(at) = view.left_out_at else { return said };
    format!(
        "{said}\n  An event was left out {}: 1,000 deliveries waited for this webhook already. \
         See why with `weft webhooks deliveries {}`",
        crate::agents::ago(now_ms.saturating_sub(at) / 1000),
        view.id
    )
}

/// One delivery, and under it why its last try failed, where one did.
fn delivery_line(delivery: &WebhookDeliveryView) -> String {
    let said = format!("{}  {}  tries {}", delivery.event, delivery.status, delivery.tries);
    delivery.last_error.as_ref().map_or_else(|| said.clone(), |error| format!("{said}\n  {error}"))
}

#[cfg(test)]
mod tests {
    use weft_domain::{MOST_WEBHOOK_DELIVERIES_WAITING, WebhookEventType};

    use super::*;

    fn view() -> WebhookView {
        WebhookView {
            id: "whook_1".to_owned(),
            url: "https://hooks.example.com/weft".to_owned(),
            events: vec!["deploy.succeeded".to_owned()],
            enabled: true,
            created_at: 1,
            updated_at: 1,
            left_out_at: None,
        }
    }

    #[test]
    fn the_secret_is_printed_once_and_never_in_the_list() {
        let created = WebhookCreated {
            id: view().id,
            url: view().url,
            events: view().events,
            enabled: true,
            created_at: 1,
            updated_at: 1,
            secret: "whsec_secret".to_owned(),
        };
        let said = text(&WebhooksDone::Created(created), 1);
        assert!(said.contains("Signing secret (shown once): whsec_secret"), "{said}");
        assert!(said.contains("whook_1"), "{said}");
        let listed = text(&WebhooksDone::Listed(vec![view()]), 1);
        assert!(listed.contains("https://hooks.example.com/weft"), "{listed}");
        assert!(!listed.contains("whsec_"), "{listed}");
    }

    #[test]
    fn create_lists_every_event_a_webhook_may_ask_for_and_no_other() {
        let command = WebhooksCommand::augment_subcommands(clap::Command::new("webhooks"));
        let create = command.find_subcommand("create").unwrap();
        let event = create.get_arguments().find(|arg| arg.get_id() == "event").unwrap();
        let help = event.get_help().unwrap().to_string();
        for event in WebhookEventType::ALL {
            assert_eq!(help.contains(event.as_str()), WebhookEventType::OFFERED.contains(&event), "{help}");
        }
    }

    #[test]
    fn a_test_and_its_deliveries_name_the_event() {
        let tested =
            WebhookTested { id: "whook_1".to_owned(), delivery: 1, event: "deploy.succeeded".to_owned() };
        assert!(text(&WebhooksDone::Tested(tested), 1).contains("deploy.succeeded"));
        let said = text(&WebhooksDone::Deliveries(vec![delivery("pending", None)]), 1);
        assert_eq!(said, "deploy.succeeded  pending  tries 2");
    }

    fn delivery(status: &str, last_error: Option<&str>) -> WebhookDeliveryView {
        WebhookDeliveryView {
            id: 1,
            event: "deploy.succeeded".to_owned(),
            msg_id: "msg_2".to_owned(),
            status: status.to_owned(),
            tries: 2,
            last_status_code: None,
            last_error: last_error.map(str::to_owned),
            created_at: 1,
            delivered_at: None,
            due: 1,
        }
    }

    #[test]
    fn a_delivery_says_under_it_why_its_last_try_failed() {
        let why = "the webhook endpoint answered HTTP 503";
        let rows = vec![delivery("failed", Some(why)), delivery("succeeded", None)];
        assert_eq!(
            text(&WebhooksDone::Deliveries(rows), 1),
            format!("deploy.succeeded  failed  tries 2\n  {why}\ndeploy.succeeded  succeeded  tries 2")
        );
    }

    #[test]
    fn a_webhook_that_left_an_event_out_says_when_and_where_to_see_why() {
        let hour = 3_600_000;
        let full = WebhookView { left_out_at: Some(hour), ..view() };
        let alone = "whook_1  https://hooks.example.com/weft  deploy.succeeded  on";
        let told = format!(
            "{alone}\n  An event was left out 3h ago: 1,000 deliveries waited for this webhook already. \
             See why with `weft webhooks deliveries whook_1`"
        );
        for done in [WebhooksDone::Shown(full.clone()), WebhooksDone::Updated(full.clone())] {
            assert_eq!(text(&done, 4 * hour), told);
        }
        let listed = WebhooksDone::Listed(vec![full, view()]);
        assert_eq!(text(&listed, 4 * hour), format!("{told}\n{alone}"));
        assert_eq!(MOST_WEBHOOK_DELIVERIES_WAITING, 1_000, "as the line says");
    }
}
