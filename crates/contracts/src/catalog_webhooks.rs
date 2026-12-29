//! Outbound Standard Webhooks (decision 0209), listed in `OPERATIONS`. A team names HTTPS endpoints and Weft
//! POSTs signed events there. The routes are `/v1/hooks`, not `/v1/webhooks`, which GitHub and Stripe already use.

use crate::effect::Effect;
use crate::operations::{Guard, Input, Method, Operation};

const ID: Input =
    Input { name: "id", summary: "The webhook's id, from `weft webhooks`", required: true, flag: false };

pub(crate) const LIST: Operation = Operation {
    id: "webhooks.list",
    guard: Guard::Team,
    effect: Effect::READS,
    method: Method::Get,
    path: "/v1/hooks",
    cli: &["webhooks"],
    mcp_tool: "list_webhooks",
    title: "List webhooks",
    summary: "List the team's outbound webhooks: each HTTPS address and the events it receives. The signing secret is not in this list",
    inputs: &[],
};

pub(crate) const CREATE: Operation = Operation {
    id: "webhooks.create",
    guard: Guard::Team,
    effect: Effect::OPENS.every_time().outside(),
    method: Method::Post,
    path: "/v1/hooks",
    cli: &["webhooks", "create"],
    mcp_tool: "create_webhook",
    title: "Create a webhook",
    summary: "Name an HTTPS address that receives Standard Webhooks when a deploy starts or ends, or a server goes offline or needs attention. The signing secret is shown once, in this answer",
    inputs: &[
        Input {
            name: "url",
            summary: "The HTTPS address to POST events to, with no username or password and not a private or local address",
            required: true,
            flag: false,
        },
        Input {
            name: "events",
            summary: "Event types, separated by commas: deploy.started, deploy.succeeded, deploy.failed, server.offline, server.hygiene_alert",
            required: true,
            flag: false,
        },
    ],
};

pub(crate) const SHOW: Operation = Operation {
    id: "webhooks.show",
    guard: Guard::Team,
    effect: Effect::READS,
    method: Method::Get,
    path: "/v1/hooks/{id}",
    cli: &["webhooks", "show"],
    mcp_tool: "get_webhook",
    title: "Show a webhook",
    summary: "Show one outbound webhook. The signing secret is not in this answer",
    inputs: &[ID],
};

pub(crate) const UPDATE: Operation = Operation {
    id: "webhooks.update",
    guard: Guard::Team,
    effect: Effect::OVERWRITES.outside(),
    method: Method::Put,
    path: "/v1/hooks/{id}",
    cli: &["webhooks", "update"],
    mcp_tool: "update_webhook",
    title: "Change a webhook",
    summary: "Change an outbound webhook's address, the events it receives, or whether it is on. A field left out stays as it is",
    inputs: &[
        ID,
        Input {
            name: "url",
            summary: "The HTTPS address to POST events to, with no username or password and not a private or local address",
            required: false,
            flag: false,
        },
        Input {
            name: "events",
            summary: "Event types, separated by commas, replacing the ones it receives",
            required: false,
            flag: false,
        },
        Input {
            name: "enabled",
            summary: "Whether the webhook receives events: on or off",
            required: false,
            flag: false,
        },
    ],
};

pub(crate) const DELETE: Operation = Operation {
    id: "webhooks.delete",
    guard: Guard::Team,
    effect: Effect::OVERWRITES,
    method: Method::Delete,
    path: "/v1/hooks/{id}",
    cli: &["webhooks", "delete"],
    mcp_tool: "delete_webhook",
    title: "Delete a webhook",
    summary: "Remove an outbound webhook. Deliveries already queued are not sent",
    inputs: &[ID],
};

pub(crate) const ROTATE: Operation = Operation {
    id: "webhooks.rotate",
    guard: Guard::Team,
    effect: Effect::OVERWRITES.every_time(),
    method: Method::Post,
    path: "/v1/hooks/{id}/rotate",
    cli: &["webhooks", "rotate"],
    mcp_tool: "rotate_webhook_secret",
    title: "Rotate a webhook's signing secret",
    summary: "Replace an outbound webhook's signing secret. The new secret is shown once, and the previous one stops working",
    inputs: &[ID],
};

pub(crate) const TEST: Operation = Operation {
    id: "webhooks.test",
    guard: Guard::Team,
    effect: Effect::ADDS.every_time().outside(),
    method: Method::Post,
    path: "/v1/hooks/{id}/test",
    cli: &["webhooks", "test"],
    mcp_tool: "test_webhook",
    title: "Send a test webhook",
    summary: "Queue a test delivery to an outbound webhook. It is of the first event the webhook asked for when none is named",
    inputs: &[
        ID,
        Input {
            name: "event",
            summary: "The event to send; the first the webhook asked for when left out",
            required: false,
            flag: false,
        },
    ],
};

pub(crate) const DELIVERIES: Operation = Operation {
    id: "webhooks.deliveries",
    guard: Guard::Team,
    effect: Effect::READS,
    method: Method::Get,
    path: "/v1/hooks/{id}/deliveries",
    cli: &["webhooks", "deliveries"],
    mcp_tool: "list_webhook_deliveries",
    title: "List a webhook's deliveries",
    summary: "List an outbound webhook's recent deliveries, newest first: the event, whether it was sent, and the last error",
    inputs: &[ID],
};

#[cfg(test)]
mod tests {
    use weft_domain::WebhookEventType;

    use super::*;

    /// Two events were listed that nothing raised.
    #[test]
    fn lists_every_event_a_webhook_may_ask_for_and_no_other() {
        let events = CREATE.inputs.iter().find(|input| input.name == "events").unwrap().summary;
        for event in WebhookEventType::ALL {
            assert_eq!(
                events.contains(event.as_str()),
                WebhookEventType::OFFERED.contains(&event),
                "{event}"
            );
        }
    }
}
