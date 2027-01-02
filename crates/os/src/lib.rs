//! What the adapters and bins share of the operating system they run on, so each of these has one home: waiting for
//! another program, which always has a limit ([`output_within`], [`output_at_most`], [`printing_within`],
//! [`status_within`], [`wait_within`]), the file a process's output goes to ([`output`]), read as it grows and held to a
//! size, a unix socket's connections, answered by a listener nothing ends ([`answer_each`]), a private folder in a place
//! others can write in ([`PrivateDir`]), pasta asked again for a network where the server changed as it made one
//! ([`made_by_pasta`]), and the X pixel put into a site's pages ([`pixel::inject`], decision 2578).

mod child;
mod connections;
pub mod output;
mod pasta;
pub mod pixel;
mod private_dir;

pub use child::{
    Signal, output_at_most, output_within, printing_within, signal_group, status_within, wait_within,
};
pub use connections::{Answer, answer_each};
pub use pasta::made_by_pasta;
pub use private_dir::PrivateDir;
