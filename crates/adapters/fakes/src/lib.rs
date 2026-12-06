//! In-memory fakes, one per port. Each passes its port's contract suite from `weft-testkit`, so a test that
//! passes against a fake says something about the real adapter too.

use std::sync::{Mutex, MutexGuard, PoisonError};

mod abuse;
mod accounts;
mod activity;
mod allowances;
mod analytics;
mod background_jobs;
mod billing;
mod blobs;
mod build_cache;
mod build_tools;
mod bypass;
mod certificates;
mod changes;
mod clock;
mod clouds;
mod compute;
mod deployments;
mod disk_writes;
mod dns;
mod domains;
mod edges;
mod env;
mod github;
mod github_app;
mod idempotency;
mod ids;
mod image_builder;
mod images;
mod importer;
mod jobs;
mod logs;
mod message_auth;
mod metrics;
mod moves;
mod object_store;
mod projects;
mod pull_requests;
mod remote_shell;
mod repo_files;
mod rollouts;
mod runtime;
mod sealer;
mod servers;
mod signatures;
mod ssh_keys;
mod storage;
mod tokens;
mod toolchains;
mod uptime;
mod uptime_probe;

pub use abuse::{FakeReputation, MemoryAbuse};
pub use accounts::MemoryAccounts;
pub use activity::MemoryActivity;
pub use allowances::MemoryAllowances;
pub use analytics::RecordingAnalytics;
pub use background_jobs::MemoryBackgroundJobs;
pub use billing::{FakeStripe, HeldBilling, MemoryBilling, PLAN_PRICE};
pub use build_cache::MemoryBuildCache;
pub use build_tools::{FixtureSource, ScriptedRunner};
pub use bypass::MemoryBypass;
pub use certificates::TestCa;
pub use changes::MemoryChangeFeed;
pub use clock::ManualClock;
pub use clouds::MemoryClouds;
pub use compute::FakeCloud;
pub use deployments::MemoryDeployments;
pub use disk_writes::MemoryDiskWrites;
pub use dns::MemoryDns;
pub use domains::MemoryDomains;
pub use env::MemoryEnv;
pub use github::FakeGitHub;
pub use github_app::{FakeGitHubApp, MemoryInstallations};
pub use idempotency::MemoryIdempotency;
pub use ids::SequentialIds;
pub use image_builder::FakeImageBuilder;
pub use images::{FakeImageHost, MarkingImages};
pub use importer::FakeHost;
pub use jobs::MemoryJobs;
pub use logs::MemoryLogs;
pub use message_auth::TestMessageAuth;
pub use metrics::MemoryMetrics;
pub use object_store::MemoryStore;
pub use projects::MemoryProjects;
pub use pull_requests::FakePullRequests;
pub use remote_shell::{Answer, FakeServers, RanCommand};
pub use repo_files::MemoryFiles;
pub use rollouts::MemoryRollouts;
pub use runtime::MemoryRuntime;
pub use sealer::TestSealer;
pub use servers::MemoryServers;
pub use signatures::{TestSignatureCheck, TestSigner};
pub use ssh_keys::TestSshKeys;
pub use storage::{FakeBuckets, MemoryStorage};
pub use tokens::TestTokens;
pub use toolchains::MemoryToolchains;
pub use uptime::MemoryUptime;
pub use uptime_probe::CannedProbe;

/// A poisoned lock means another test thread panicked; the data is still usable for a fake.
fn lock<T>(mutex: &Mutex<T>) -> MutexGuard<'_, T> {
    mutex.lock().unwrap_or_else(PoisonError::into_inner)
}
