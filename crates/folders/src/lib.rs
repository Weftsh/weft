//! Folders a repository, a build or an app wrote, touched by the agent. Whoever wrote one chose every
//! name in it, may have put a link anywhere on a path through it, and, where an app is running in it, may swap a
//! folder for a link between a look and a use; the agent is often root, and what it writes, removes, reads or hands
//! over must stay in that folder all the same. So a path through one is never handed to the system whole: each
//! folder is opened from the one above it, a link never followed, and what is done is done by its descriptor.
//!
//! Nothing here recurses, and a bounded number of folders is held open at once, since a tree may be as deep as its
//! disk has room for; and a file is read to a limit its reader names.

mod copy;
mod descent;
mod entry;
mod folder;
mod remove;
#[cfg(target_os = "linux")]
mod rooted;
mod walk;

pub use copy::{Owner, copy, data_after};
pub use entry::{Entry, Kind, Meta};
pub use folder::{Folder, path_of, read_to};
pub use remove::remove;
#[cfg(target_os = "linux")]
pub use rooted::folder_in_root;
pub use walk::Next;
