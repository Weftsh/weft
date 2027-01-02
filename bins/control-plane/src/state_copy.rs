//! A copy of the parts every handler shares, made only where one shared already is changed (`AppState`'s `deref_mut`),
//! and what is printed of them: Weft's domains, and none of its keys.

use std::sync::Arc;

use crate::state::{AppState, Parts};
use crate::stores::Stores;

impl<S: Stores> Clone for Parts<S> {
    fn clone(&self) -> Self {
        Self {
            projects: Arc::clone(&self.projects),
            deployments: Arc::clone(&self.deployments),
            jobs: Arc::clone(&self.jobs),
            servers: Arc::clone(&self.servers),
            env: Arc::clone(&self.env),
            logs: Arc::clone(&self.logs),
            custom_domains: Arc::clone(&self.custom_domains),
            bypass_tokens: Arc::clone(&self.bypass_tokens),
            accounts: Arc::clone(&self.accounts),
            clouds: Arc::clone(&self.clouds),
            activity: Arc::clone(&self.activity),
            idempotency: Arc::clone(&self.idempotency),
            storage: Arc::clone(&self.storage),
            metrics: Arc::clone(&self.metrics),
            uptime: Arc::clone(&self.uptime),
            background_jobs: Arc::clone(&self.background_jobs),
            rollouts: Arc::clone(&self.rollouts),
            disk_writes: Arc::clone(&self.disk_writes),
            billing: Arc::clone(&self.billing),
            allowances: Arc::clone(&self.allowances),
            reports: Arc::clone(&self.reports),
            uploads: Arc::clone(&self.uploads),
            app_states: Arc::clone(&self.app_states),
            networks: Arc::clone(&self.networks),
            marketplace: Arc::clone(&self.marketplace),
            share_links: Arc::clone(&self.share_links),
            production_keys: Arc::clone(&self.production_keys),
            referrals: Arc::clone(&self.referrals),
            hygiene: Arc::clone(&self.hygiene),
            archives: Arc::clone(&self.archives),
            webhooks: Arc::clone(&self.webhooks),
            webhook_sending: self.webhook_sending.clone(),
            abuse: self.abuse,
            counted: Arc::clone(&self.counted),
            visitors: Arc::clone(&self.visitors),
            stripe: self.stripe.clone(),
            buckets: self.buckets.clone(),
            vendors: self.vendors.clone(),
            tokens: Arc::clone(&self.tokens),
            sealer: Arc::clone(&self.sealer),
            github_webhook: self.github_webhook.clone(),
            github: self.github.clone(),
            weft_app: self.weft_app.clone(),
            signer: Arc::clone(&self.signer),
            importer: self.importer.clone(),
            reputation: self.reputation.clone(),
            domain_checks: self.domain_checks.clone(),
            pull_requests: self.pull_requests.clone(),
            app_pull_requests: self.app_pull_requests.clone(),
            mailer: self.mailer.clone(),
            analytics: self.analytics.clone(),
            environment: self.environment,
            analytics_origin: self.analytics_origin.clone(),
            server_lines: self.server_lines.clone(),
            ssh_keys: Arc::clone(&self.ssh_keys),
            shell: self.shell.clone(),
            releases_url: self.releases_url.clone(),
            release_version: self.release_version.clone(),
            freeze_previews_after: self.freeze_previews_after,
            open_sign_up: self.open_sign_up,
            demo: self.demo,
            public_url: self.public_url.clone(),
            mcp_url: self.mcp_url.clone(),
            dashboard: self.dashboard.clone(),
            ids: Arc::clone(&self.ids),
            clock: Arc::clone(&self.clock),
            domains: self.domains.clone(),
            token: self.token.clone(),
            also_let_in: self.also_let_in.clone(),
            server_keys: Arc::clone(&self.server_keys),
            app_keys: Arc::clone(&self.app_keys),
            macs: self.macs.clone(),
            secret_keys: self.secret_keys.clone(),
            build_policy: self.build_policy,
            changes: self.changes.clone(),
            names_published: Arc::clone(&self.names_published),
            preview_wildcard: self.preview_wildcard,
            challenges_published: Arc::clone(&self.challenges_published),
            database: self.database.clone(),
            without_server: Arc::clone(&self.without_server),
        }
    }
}

impl<S: Stores> std::fmt::Debug for AppState<S> {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        (**self).fmt(f)
    }
}

impl<S: Stores> std::fmt::Debug for Parts<S> {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("AppState").field("domains", &self.domains).finish_non_exhaustive()
    }
}
