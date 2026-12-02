//! Ports: what the application needs from the world, as traits.
//!
//! Each port has an in-memory fake in `weft-adapter-fakes` and a contract suite in `weft-testkit` that the
//! fake and every real adapter pass unchanged. Async methods return `impl Future + Send` so adapters can be
//! driven from any executor and the application never names one.

pub mod clock;
pub mod commands;
pub mod config;
pub mod deployments;
pub mod ids;
pub mod jobs;
pub mod object_store;
pub mod projects;
pub mod runtime;
pub mod servers;
pub mod source;

pub use clock::Clock;
pub use commands::{CommandError, CommandOutcome, CommandRunner, CommandSpec};
pub use config::{ConfigError, ConfigSource, RepoFiles};
pub use deployments::{DeploymentStore, DeploymentStoreError};
pub use ids::Ids;
pub use jobs::{JobQueue, JobQueueError};
pub use object_store::{ObjectStore, StoreError, StoreOperation};
pub use projects::{ProjectStore, ProjectStoreError};
pub use runtime::{ProcessSpec, ProcessStatus, Runtime, RuntimeError};
pub use servers::{ServerStore, ServerStoreError};
pub use source::{Source, SourceError};
