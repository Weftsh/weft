//! The parts of the state a control plane may be started with in place of its defaults: the outside services it
//! is given (GitHub, analytics, a cloud), and stand-ins for them in tests.

use std::sync::Arc;

use weft_domain::CloudKind;
use weft_ports::{ComputeProvider, GitHubSignIn, Importer, MessageAuth, PullRequests, RemoteShell, Signer};

use crate::cloud::Cloud;
use crate::own_macs::OwnMacs;
use crate::shell::Shell;
use crate::state::{AppState, Stores};

impl<S: Stores> AppState<S> {
    /// Shares changes with the other control planes on the store through `changes` (decision 0043).
    #[must_use]
    pub fn with_changes(mut self, changes: crate::changes::Changes) -> Self {
        self.changes = changes;
        self
    }

    /// Keeps to the share `stores` has of the database's connections, and names what failed in it (decision 0244).
    #[must_use]
    pub fn with_database(mut self, stores: &weft_adapter_postgres::PgStores) -> Self {
        let analytics_key = self.database.analytics_key.clone();
        self.database = crate::database_settings::Database::of(stores, analytics_key);
        self
    }

    /// Seals, signs and checks under the keys `keys` holds (decision 0176), in place of keys that live as long as this
    /// process.
    #[must_use]
    pub fn with_secret_keys(mut self, keys: crate::secret_keys::SecretKeys) -> Self {
        self.sealer = Arc::clone(&keys.sealer) as Arc<dyn weft_ports::Sealer>;
        self.server_keys = Arc::clone(&keys.server_keys) as Arc<dyn MessageAuth>;
        self.app_keys = Arc::clone(&keys.app_keys) as Arc<dyn MessageAuth>;
        self.macs = OwnMacs::of(&keys);
        self.signer = Arc::clone(&keys.signer) as Arc<dyn Signer>;
        self.secret_keys = Some(Arc::new(keys));
        self
    }

    /// Signs servers' keys with `keys` instead of a key that lives as long as this process.
    #[must_use]
    pub fn with_server_keys(mut self, keys: impl MessageAuth + 'static) -> Self {
        self.server_keys = Arc::new(keys);
        self
    }

    /// Signs apps' keys with `keys` instead of a key that lives as long as this process.
    #[must_use]
    pub fn with_app_keys(mut self, keys: impl MessageAuth + 'static) -> Self {
        self.app_keys = Arc::new(keys);
        self
    }

    /// Turns on GitHub's webhook, checking deliveries with `auth` (the webhook secret).
    #[must_use]
    pub fn with_github_webhook(mut self, auth: impl MessageAuth + 'static) -> Self {
        self.github_webhook = Some(Arc::new(auth));
        self
    }

    /// Turns on signing in with GitHub, through `github`.
    #[must_use]
    pub fn with_github(mut self, github: impl GitHubSignIn + 'static) -> Self {
        self.github = Some(Arc::new(github));
        self
    }

    /// Believes the proxies at `proxies`, and nobody else, about who a visitor is (`WEFT_TRUSTED_PROXIES`).
    #[must_use]
    pub fn with_trusted_proxies(mut self, proxies: Vec<weft_domain::IpNet>) -> Self {
        self.visitors = Arc::new(crate::visitors::Visitors::behind(proxies));
        self
    }

    /// Signs preview grants with `signer` instead of a key that lives as long as this process.
    #[must_use]
    pub fn with_signer(mut self, signer: impl Signer + 'static) -> Self {
        self.signer = Arc::new(signer);
        self
    }

    /// Comments each pull request's preview link through `pull_requests`, with the operator's own token
    /// (decision 0032).
    #[must_use]
    pub fn with_pull_requests(mut self, pull_requests: impl PullRequests + 'static) -> Self {
        self.pull_requests = Some(crate::pull_requests::OperatorsToken::new(pull_requests));
        self
    }

    /// Comments the pull requests of each repository a team's installation of the GitHub App covers through
    /// `pull_requests`, holding a token from that installation for that repository alone (decision 0092), in place
    /// of the operator's token.
    #[must_use]
    pub fn with_app_pull_requests(mut self, pull_requests: impl PullRequests + 'static) -> Self {
        self.app_pull_requests = Some(Arc::new(pull_requests));
        self
    }

    /// Imports projects from another host through `importer`.
    #[must_use]
    pub fn with_importer(mut self, importer: impl Importer + 'static) -> Self {
        self.importer = Some(Arc::new(importer));
        self
    }

    /// Checks apps' addresses with `reputation` (decision 0089): Google's Web Risk, or a stand-in a test also holds.
    #[must_use]
    pub fn with_reputation<R: weft_ports::UrlReputation + 'static>(mut self, reputation: Arc<R>) -> Self {
        self.reputation = Some(reputation);
        self
    }

    /// Checks custom domains with `checking` (decision 0098): DNS and HTTPS asked as a visitor's machine asks them, or
    /// stand-ins a test also holds.
    #[must_use]
    pub fn with_domain_checks(mut self, checking: crate::domain_checks::DomainChecking) -> Self {
        self.domain_checks = Some(checking);
        self
    }

    /// Mails alerts through `mailer` (decision 0100): the operator's SMTP relay, or a stand-in a test also holds.
    #[must_use]
    pub fn with_mailer(mut self, mailer: impl weft_ports::Mailer + 'static) -> Self {
        self.mailer = Some(Arc::new(mailer));
        self
    }

    /// Whether this control plane mails alerts.
    pub fn mails(&self) -> bool {
        self.mailer.is_some()
    }

    /// Sends product analytics to `analytics` (decision 0028).
    #[must_use]
    pub fn with_analytics(mut self, analytics: impl weft_ports::Analytics + 'static) -> Self {
        self.analytics = Some(Arc::new(analytics));
        self
    }

    /// Makes teams' ids there with `key`, in place of one that lives as long as this process.
    #[must_use]
    pub fn with_analytics_key(mut self, key: crate::analytics_id::AnalyticsKey) -> Self {
        self.database.analytics_key = key;
        self
    }

    /// Takes lines from servers through `lines` (decision 0262).
    #[must_use]
    pub fn with_server_lines(mut self, lines: crate::server_lines::ServerLines) -> Self {
        self.server_lines = Some(Arc::new(lines));
        self
    }

    /// Reaches servers over SSH through `shell` instead of SSH itself.
    #[must_use]
    pub fn with_shell(mut self, shell: impl RemoteShell + 'static) -> Self {
        self.shell = Shell(Arc::new(shell));
        self
    }

    /// Creates `kind`'s servers with `provider` instead of the real cloud.
    #[must_use]
    pub fn with_cloud(mut self, kind: CloudKind, provider: impl ComputeProvider + 'static) -> Self {
        self.vendors.clouds.retain(|(k, _)| *k != kind);
        self.vendors.clouds.push((kind, Cloud::new(provider)));
        self
    }
}
