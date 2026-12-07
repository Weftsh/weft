//! Local disk: what a checkout holds (`FsRepo`), and a project's build cache (`FsBuildCache`, decision 0079).

mod build_cache;
mod repo;

pub use build_cache::FsBuildCache;
pub use repo::FsRepo;
