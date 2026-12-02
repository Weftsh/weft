//! Use cases: what Weft does, written against ports so every one runs in tests with fakes.

pub mod deploy_config;
pub mod deployments;
pub mod projects;
pub mod storage_check;

pub use deploy_config::resolve_config;
pub use deployments::{DeployError, DeploymentList, Deployments};
pub use projects::{NewProject, ProjectError, Projects};
pub use storage_check::{StorageCheckError, check_storage};
