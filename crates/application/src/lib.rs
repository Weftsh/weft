//! Use cases: what Weft does, written against ports so every one runs in tests with fakes.

pub mod storage_check;

pub use storage_check::{StorageCheckError, check_storage};
