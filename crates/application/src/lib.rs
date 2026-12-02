//! Use cases: what Weft does, written against ports so every one runs in tests with fakes.

pub mod projects;
pub mod storage_check;

pub use projects::{NewProject, ProjectError, Projects};
pub use storage_check::{StorageCheckError, check_storage};
