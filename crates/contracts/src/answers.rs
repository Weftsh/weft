//! What each operation answers when it succeeds (decision 0110): its status, and the contract type of its JSON body,
//! from which the OpenAPI document's schemas are derived (utoipa). Every operation in `OPERATIONS` has one line here,
//! and a test holds the two lists to each other; the control plane's tests hold every answer they are given to the
//! document, so a line here that names the wrong type fails there.

use std::collections::BTreeMap;

use serde_json::{Value, json};
use utoipa::ToSchema;

use crate::{
    AbuseView, AccessView, ActivityView, AlertAddressAdded, AlertAddressRemoved, AlertAddressView,
    AlertSettingsView, AppKeyRotated, AppKeyView, BillingView, BlobList, BlobRemoved, BypassCreated,
    BypassList, BypassRevoked, CheckoutLink, CloudDisconnected, CloudServerCreated, CloudServerDestroyed,
    CloudView, DeployPlan, DeploymentView, DomainList, DomainRemoved, DomainView, EdgeShown, EdgeView,
    EnvChanged, EnvCopied, EnvExported, EnvList, EnvValues, FirewallView, GitHubRepositories, ImportReport,
    InstallScript, JobList, JobView, KeyRevoked, KeyRotated, LogView, MarketplaceBackupView,
    MarketplaceCatalogItem, MarketplaceRewired, MarketplaceServiceDeleted, MarketplaceServiceView,
    MemberAdded, MemberList, MemberRemoved, MetricsView, NetworkDeleted, NetworkView, PortalLink,
    PreviewRemoved, ProjectDeleted, ProjectView, ReferralView, ReportDismissed, Restored, RolloutView,
    RouterLinks, RunOutput, RunView, SecretKeyView, ServerConnected, ServerDiagnosis, ServerDrained,
    ServerInstalled, ServerRemoved, ServerUndrained, ServerView, ServerWeftLogs, ShareLinkList,
    ShareLinkRevoked, ShareLinkView, SignedBlob, SizesView, StoragePolicy, StorageStatus, TakedownView,
    TokenCreated, TokenRevoked, TokenView, UploadView, UptimeView, WebhookCreated, WebhookDeleted,
    WebhookDeliveryView, WebhookSecretRotated, WebhookTested, WebhookView, WhoAmI,
};

/// The JSON schemas a document's answers need, by name, as `#/components/schemas` holds them.
pub type Schemas = BTreeMap<String, Value>;

/// The JSON body of an answer: its schema, once the schemas it refers to are kept.
#[derive(Clone, Copy, Debug)]
pub struct Body(fn(&mut Schemas) -> Value);

impl Body {
    /// Its schema (a reference to a kept one, or a list of them), keeping in `schemas` every schema it needs.
    pub fn schema(self, schemas: &mut Schemas) -> Value {
        (self.0)(schemas)
    }
}

/// What one operation answers when it succeeds.
#[derive(Clone, Copy, Debug)]
pub struct Answer {
    pub id: &'static str,
    /// The statuses it succeeds with, the usual first: `201`, or `200` for something already there.
    pub statuses: &'static [u16],
    pub body: Body,
    /// What it answers instead, with `200`, when asked for a dry run and that differs (`deployments.create` plans).
    pub dry_run: Option<Body>,
}

/// The answer of the operation `id`.
pub fn answer(id: &str) -> Option<&'static Answer> {
    ANSWERS.iter().find(|answer| answer.id == id)
}

/// One of the contract's types.
const fn one<T: ToSchema>() -> Body {
    Body(reference::<T>)
}

/// A list of one of the contract's types.
const fn many<T: ToSchema>() -> Body {
    Body(list::<T>)
}

fn reference<T: ToSchema>(schemas: &mut Schemas) -> Value {
    keep::<T>(schemas);
    json!({ "$ref": format!("#/components/schemas/{}", T::name()) })
}

fn list<T: ToSchema>(schemas: &mut Schemas) -> Value {
    json!({ "type": "array", "items": reference::<T>(schemas) })
}

/// Keeps `T`'s schema and every one it refers to.
pub(crate) fn keep<T: ToSchema>(schemas: &mut Schemas) {
    let mut found = Vec::new();
    T::schemas(&mut found);
    found.push((T::name().into_owned(), T::schema()));
    for (name, schema) in found {
        schemas.insert(name, serde_json::to_value(schema).unwrap_or_default());
    }
}

/// In `OPERATIONS`' order.
pub const ANSWERS: &[Answer] = &[
    Answer { id: "abuse.list", statuses: &[200], body: one::<AbuseView>(), dry_run: None },
    Answer { id: "abuse.takedown", statuses: &[200], body: one::<TakedownView>(), dry_run: None },
    Answer { id: "abuse.restore", statuses: &[200], body: one::<Restored>(), dry_run: None },
    Answer { id: "abuse.dismiss", statuses: &[200], body: one::<ReportDismissed>(), dry_run: None },
    Answer { id: "access.show", statuses: &[200], body: one::<AccessView>(), dry_run: None },
    Answer { id: "access.allow", statuses: &[200], body: one::<AccessView>(), dry_run: None },
    Answer { id: "access.deny", statuses: &[200], body: one::<AccessView>(), dry_run: None },
    Answer { id: "access.protect_production", statuses: &[200], body: one::<AccessView>(), dry_run: None },
    Answer { id: "access.private", statuses: &[200], body: one::<AccessView>(), dry_run: None },
    Answer { id: "share.create", statuses: &[201], body: one::<ShareLinkView>(), dry_run: None },
    Answer { id: "share_links.list", statuses: &[200], body: one::<ShareLinkList>(), dry_run: None },
    Answer { id: "share_links.revoke", statuses: &[200], body: one::<ShareLinkRevoked>(), dry_run: None },
    Answer { id: "agents.rollout", statuses: &[200], body: one::<RolloutView>(), dry_run: None },
    Answer { id: "agents.halt", statuses: &[200], body: one::<RolloutView>(), dry_run: None },
    Answer { id: "secret_key.status", statuses: &[200], body: one::<SecretKeyView>(), dry_run: None },
    Answer { id: "blobs.upload", statuses: &[200], body: one::<SignedBlob>(), dry_run: None },
    Answer { id: "blobs.url", statuses: &[200], body: one::<SignedBlob>(), dry_run: None },
    Answer { id: "blobs.list", statuses: &[200], body: one::<BlobList>(), dry_run: None },
    Answer { id: "blobs.delete", statuses: &[200], body: one::<BlobRemoved>(), dry_run: None },
    Answer { id: "uploads.create", statuses: &[201], body: one::<UploadView>(), dry_run: None },
    Answer { id: "clouds.connect", statuses: &[201], body: one::<CloudView>(), dry_run: None },
    Answer { id: "clouds.list", statuses: &[200], body: many::<CloudView>(), dry_run: None },
    Answer { id: "clouds.disconnect", statuses: &[200], body: one::<CloudDisconnected>(), dry_run: None },
    Answer { id: "clouds.scaling", statuses: &[200], body: one::<CloudView>(), dry_run: None },
    Answer { id: "clouds.limit", statuses: &[200], body: one::<CloudView>(), dry_run: None },
    Answer { id: "clouds.size", statuses: &[200], body: one::<CloudView>(), dry_run: None },
    Answer { id: "clouds.sizes", statuses: &[200], body: one::<SizesView>(), dry_run: None },
    Answer { id: "clouds.sizes_for_token", statuses: &[200], body: one::<SizesView>(), dry_run: None },
    Answer { id: "activity.list", statuses: &[200], body: many::<ActivityView>(), dry_run: None },
    Answer { id: "servers.label", statuses: &[200], body: one::<ServerView>(), dry_run: None },
    Answer { id: "servers.weft_logs", statuses: &[200], body: one::<ServerWeftLogs>(), dry_run: None },
    Answer { id: "servers.create", statuses: &[201], body: one::<CloudServerCreated>(), dry_run: None },
    Answer { id: "servers.destroy", statuses: &[200], body: one::<CloudServerDestroyed>(), dry_run: None },
    Answer { id: "billing.show", statuses: &[200], body: one::<BillingView>(), dry_run: None },
    Answer { id: "billing.checkout", statuses: &[200], body: one::<CheckoutLink>(), dry_run: None },
    Answer { id: "billing.portal", statuses: &[200], body: one::<PortalLink>(), dry_run: None },
    Answer { id: "referrals.show", statuses: &[200], body: one::<ReferralView>(), dry_run: None },
    Answer { id: "referrals.copied", statuses: &[200], body: one::<ReferralView>(), dry_run: None },
    Answer { id: "edge.show", statuses: &[200], body: one::<EdgeShown>(), dry_run: None },
    Answer { id: "edge.enable", statuses: &[201], body: one::<EdgeView>(), dry_run: None },
    Answer { id: "edge.disable", statuses: &[200], body: one::<EdgeView>(), dry_run: None },
    Answer { id: "firewall.show", statuses: &[200], body: one::<FirewallView>(), dry_run: None },
    Answer { id: "firewall.block", statuses: &[200], body: one::<FirewallView>(), dry_run: None },
    Answer { id: "firewall.allow", statuses: &[200], body: one::<FirewallView>(), dry_run: None },
    Answer { id: "firewall.remove", statuses: &[200], body: one::<FirewallView>(), dry_run: None },
    Answer { id: "firewall.limit", statuses: &[200], body: one::<FirewallView>(), dry_run: None },
    Answer { id: "firewall.cloudflare", statuses: &[200], body: one::<FirewallView>(), dry_run: None },
    Answer {
        id: "marketplace.catalog",
        statuses: &[200],
        body: many::<MarketplaceCatalogItem>(),
        dry_run: None,
    },
    Answer {
        id: "marketplace.list",
        statuses: &[200],
        body: many::<MarketplaceServiceView>(),
        dry_run: None,
    },
    Answer { id: "marketplace.show", statuses: &[200], body: one::<MarketplaceServiceView>(), dry_run: None },
    Answer {
        id: "marketplace.provision",
        statuses: &[201],
        body: one::<MarketplaceServiceView>(),
        dry_run: None,
    },
    Answer {
        id: "marketplace.delete",
        statuses: &[200, 202],
        body: one::<MarketplaceServiceDeleted>(),
        dry_run: None,
    },
    Answer { id: "marketplace.link", statuses: &[200], body: one::<MarketplaceRewired>(), dry_run: None },
    Answer { id: "marketplace.unlink", statuses: &[200], body: one::<MarketplaceRewired>(), dry_run: None },
    Answer {
        id: "marketplace.backup_config",
        statuses: &[200],
        body: one::<MarketplaceServiceView>(),
        dry_run: None,
    },
    Answer {
        id: "marketplace.backup",
        statuses: &[201],
        body: one::<MarketplaceBackupView>(),
        dry_run: None,
    },
    Answer {
        id: "marketplace.backups",
        statuses: &[200],
        body: many::<MarketplaceBackupView>(),
        dry_run: None,
    },
    Answer {
        id: "marketplace.restore",
        statuses: &[200],
        body: one::<MarketplaceBackupView>(),
        dry_run: None,
    },
    Answer { id: "networks.list", statuses: &[200], body: many::<NetworkView>(), dry_run: None },
    Answer { id: "networks.show", statuses: &[200], body: one::<NetworkView>(), dry_run: None },
    Answer { id: "networks.create", statuses: &[201], body: one::<NetworkView>(), dry_run: None },
    Answer { id: "networks.delete", statuses: &[200], body: one::<NetworkDeleted>(), dry_run: None },
    Answer { id: "networks.add", statuses: &[200], body: one::<NetworkView>(), dry_run: None },
    Answer { id: "networks.remove", statuses: &[200], body: one::<NetworkView>(), dry_run: None },
    Answer {
        id: "networks.previews_reach_production",
        statuses: &[200],
        body: one::<NetworkView>(),
        dry_run: None,
    },
    Answer { id: "github.repositories", statuses: &[200], body: one::<GitHubRepositories>(), dry_run: None },
    Answer { id: "jobs.enqueue", statuses: &[200], body: one::<JobView>(), dry_run: None },
    Answer { id: "jobs.list", statuses: &[200], body: one::<JobList>(), dry_run: None },
    Answer { id: "app_key.get", statuses: &[200], body: one::<AppKeyView>(), dry_run: None },
    Answer { id: "app_key.rotate", statuses: &[200], body: one::<AppKeyRotated>(), dry_run: None },
    Answer { id: "storage.connect", statuses: &[200], body: one::<StorageStatus>(), dry_run: None },
    Answer { id: "storage.show", statuses: &[200], body: one::<StorageStatus>(), dry_run: None },
    Answer { id: "storage.disconnect", statuses: &[200], body: one::<StorageStatus>(), dry_run: None },
    Answer { id: "storage.policy", statuses: &[200], body: one::<StoragePolicy>(), dry_run: None },
    Answer { id: "projects.create", statuses: &[201], body: one::<ProjectView>(), dry_run: None },
    Answer { id: "import.vercel", statuses: &[200], body: one::<ImportReport>(), dry_run: None },
    Answer { id: "projects.list", statuses: &[200], body: many::<ProjectView>(), dry_run: None },
    Answer { id: "projects.get", statuses: &[200], body: one::<ProjectView>(), dry_run: None },
    Answer { id: "projects.update", statuses: &[200], body: one::<ProjectView>(), dry_run: None },
    Answer { id: "projects.delete", statuses: &[200], body: one::<ProjectDeleted>(), dry_run: None },
    Answer { id: "projects.stop", statuses: &[200], body: one::<ProjectView>(), dry_run: None },
    Answer { id: "projects.start", statuses: &[200], body: one::<ProjectView>(), dry_run: None },
    Answer {
        id: "deployments.create",
        statuses: &[202],
        body: one::<DeploymentView>(),
        dry_run: Some(one::<DeployPlan>()),
    },
    Answer { id: "deployments.list", statuses: &[200], body: many::<DeploymentView>(), dry_run: None },
    Answer { id: "deployments.logs", statuses: &[200], body: one::<LogView>(), dry_run: None },
    Answer { id: "deployments.promote", statuses: &[200], body: one::<DeploymentView>(), dry_run: None },
    Answer { id: "projects.rollback", statuses: &[200], body: one::<DeploymentView>(), dry_run: None },
    Answer { id: "previews.remove", statuses: &[200], body: one::<PreviewRemoved>(), dry_run: None },
    Answer { id: "env.list", statuses: &[200], body: one::<EnvList>(), dry_run: None },
    Answer { id: "env.set", statuses: &[200], body: one::<EnvChanged>(), dry_run: None },
    Answer { id: "env.unset", statuses: &[200], body: one::<EnvChanged>(), dry_run: None },
    Answer { id: "env.pull", statuses: &[200], body: one::<EnvValues>(), dry_run: None },
    Answer { id: "env.copy_from", statuses: &[200], body: one::<EnvCopied>(), dry_run: None },
    Answer { id: "env.export", statuses: &[200], body: one::<EnvExported>(), dry_run: None },
    Answer { id: "domains.add", statuses: &[201], body: one::<DomainView>(), dry_run: None },
    Answer { id: "domains.list", statuses: &[200], body: one::<DomainList>(), dry_run: None },
    Answer { id: "domains.remove", statuses: &[200], body: one::<DomainRemoved>(), dry_run: None },
    Answer { id: "bypass.create", statuses: &[201], body: one::<BypassCreated>(), dry_run: None },
    Answer { id: "bypass.list", statuses: &[200], body: one::<BypassList>(), dry_run: None },
    Answer { id: "bypass.revoke", statuses: &[200], body: one::<BypassRevoked>(), dry_run: None },
    Answer { id: "logs.get", statuses: &[200], body: one::<LogView>(), dry_run: None },
    Answer { id: "logs.whole", statuses: &[200], body: one::<RouterLinks>(), dry_run: None },
    Answer { id: "runs.create", statuses: &[200], body: one::<RunView>(), dry_run: None },
    Answer { id: "runs.get", statuses: &[200], body: one::<RunOutput>(), dry_run: None },
    Answer { id: "metrics.get", statuses: &[200], body: one::<MetricsView>(), dry_run: None },
    Answer { id: "metrics.full", statuses: &[200], body: one::<RouterLinks>(), dry_run: None },
    Answer { id: "uptime.get", statuses: &[200], body: one::<UptimeView>(), dry_run: None },
    Answer { id: "auth.whoami", statuses: &[200], body: one::<WhoAmI>(), dry_run: None },
    Answer { id: "members.add", statuses: &[201, 200], body: one::<MemberAdded>(), dry_run: None },
    Answer { id: "members.list", statuses: &[200], body: one::<MemberList>(), dry_run: None },
    Answer { id: "members.remove", statuses: &[200], body: one::<MemberRemoved>(), dry_run: None },
    Answer { id: "servers.connect", statuses: &[201], body: one::<ServerConnected>(), dry_run: None },
    Answer { id: "servers.install_script", statuses: &[200], body: one::<InstallScript>(), dry_run: None },
    Answer { id: "servers.install", statuses: &[200], body: one::<ServerInstalled>(), dry_run: None },
    Answer { id: "servers.list", statuses: &[200], body: many::<ServerView>(), dry_run: None },
    Answer { id: "servers.diagnose", statuses: &[200], body: one::<ServerDiagnosis>(), dry_run: None },
    Answer { id: "servers.remove", statuses: &[200], body: one::<ServerRemoved>(), dry_run: None },
    Answer { id: "servers.drain", statuses: &[200], body: one::<ServerDrained>(), dry_run: None },
    Answer { id: "servers.undrain", statuses: &[200], body: one::<ServerUndrained>(), dry_run: None },
    Answer { id: "servers.rotate_key", statuses: &[200], body: one::<KeyRotated>(), dry_run: None },
    Answer { id: "servers.revoke_key", statuses: &[200], body: one::<KeyRevoked>(), dry_run: None },
    Answer { id: "tokens.create", statuses: &[201], body: one::<TokenCreated>(), dry_run: None },
    Answer { id: "tokens.list", statuses: &[200], body: many::<TokenView>(), dry_run: None },
    Answer { id: "tokens.revoke", statuses: &[200], body: one::<TokenRevoked>(), dry_run: None },
    Answer { id: "alerts.list", statuses: &[200], body: many::<AlertAddressView>(), dry_run: None },
    Answer { id: "alerts.add", statuses: &[201, 200], body: one::<AlertAddressAdded>(), dry_run: None },
    Answer { id: "alerts.remove", statuses: &[200], body: one::<AlertAddressRemoved>(), dry_run: None },
    Answer { id: "alerts.settings.get", statuses: &[200], body: one::<AlertSettingsView>(), dry_run: None },
    Answer {
        id: "alerts.settings.update",
        statuses: &[200],
        body: one::<AlertSettingsView>(),
        dry_run: None,
    },
    Answer { id: "webhooks.list", statuses: &[200], body: many::<WebhookView>(), dry_run: None },
    Answer { id: "webhooks.create", statuses: &[201], body: one::<WebhookCreated>(), dry_run: None },
    Answer { id: "webhooks.show", statuses: &[200], body: one::<WebhookView>(), dry_run: None },
    Answer { id: "webhooks.update", statuses: &[200], body: one::<WebhookView>(), dry_run: None },
    Answer { id: "webhooks.delete", statuses: &[200], body: one::<WebhookDeleted>(), dry_run: None },
    Answer { id: "webhooks.rotate", statuses: &[200], body: one::<WebhookSecretRotated>(), dry_run: None },
    Answer { id: "webhooks.test", statuses: &[200], body: one::<WebhookTested>(), dry_run: None },
    Answer {
        id: "webhooks.deliveries",
        statuses: &[200],
        body: many::<WebhookDeliveryView>(),
        dry_run: None,
    },
];

#[cfg(test)]
#[path = "answers_tests.rs"]
mod tests;
