//! Alerts by email (decision 0100), listed in `OPERATIONS`: the addresses a team's alerts are mailed to, each
//! confirmed by a link mailed to it; named and removed by people and the operator, never by an agent.

use crate::effect::Effect;
use crate::operations::{Guard, Input, Method, Operation};

pub(crate) const LIST: Operation = Operation {
    id: "alerts.list",
    guard: Guard::Team,
    method: Method::Get,
    path: "/v1/alerts",
    cli: &["alerts"],
    mcp_tool: "list_alert_addresses",
    title: "List alert email addresses",
    effect: Effect::READS,
    summary: "List the addresses the team's alerts are mailed to, each confirmed or waiting for someone to open the link mailed to it",
    inputs: &[],
};

pub(crate) const ADD: Operation = Operation {
    id: "alerts.add",
    guard: Guard::Team,
    method: Method::Post,
    path: "/v1/alerts",
    cli: &["alerts", "add"],
    mcp_tool: "add_alert_address",
    title: "Add an alert email address",
    effect: Effect::OPENS.every_time().outside(),
    summary: "Mail the team's alerts (a server offline or back, production down or back up, a Weft release that broke apps, the servers limit near, a takedown) to an address, once someone opens the link mailed to it and confirms",
    inputs: &[Input {
        name: "address",
        summary: "The email address, such as ops@example.com",
        required: true,
        flag: false,
    }],
};

pub(crate) const REMOVE: Operation = Operation {
    id: "alerts.remove",
    guard: Guard::Team,
    method: Method::Delete,
    path: "/v1/alerts/{address}",
    cli: &["alerts", "remove"],
    mcp_tool: "remove_alert_address",
    title: "Remove an alert email address",
    effect: Effect::OVERWRITES,
    summary: "Stop mailing the team's alerts to an address, at once",
    inputs: &[Input {
        name: "address",
        summary: "The email address, from `weft alerts`",
        required: true,
        flag: false,
    }],
};

pub(crate) const SETTINGS_GET: Operation = Operation {
    id: "alerts.settings.get",
    guard: Guard::Team,
    method: Method::Get,
    path: "/v1/alerts/settings",
    cli: &["alerts", "settings"],
    mcp_tool: "get_alert_settings",
    title: "Show uptime alert settings",
    effect: Effect::READS,
    summary: "Show the team's defaults for production uptime mail: how long downtime waits before a mail, and whether deploys pause those mails",
    inputs: &[],
};

pub(crate) const SETTINGS_UPDATE: Operation = Operation {
    id: "alerts.settings.update",
    guard: Guard::Team,
    method: Method::Put,
    path: "/v1/alerts/settings",
    cli: &["alerts", "settings", "set"],
    mcp_tool: "update_alert_settings",
    title: "Change uptime alert settings",
    effect: Effect::OVERWRITES,
    summary: "Change the team's defaults for production uptime mail (projects may override each)",
    inputs: &[
        Input {
            name: "downtime_alert_delay_seconds",
            summary: "Continuous downtime before a production-down mail, in seconds (60–3600; default 300)",
            required: false,
            flag: false,
        },
        Input {
            name: "pause_alerts_during_deploy",
            summary: "Whether deploys and promotions pause uptime mail: on or off (default on)",
            required: false,
            flag: false,
        },
    ],
};
