//! What the adapters and bins share of the operating system they run on, so each of these has one home: waiting for
//! another program, which always has a limit ([`output_within`], [`output_at_most`], [`printing_within`],
//! [`status_within`], [`wait_within`]), the file a process's output goes to ([`output`]), read as it grows and held to a
//! size, a unix socket's connections, answered by a listener nothing ends ([`answer_each`]), how many connections one
//! address may hold open at a program ([`Shares`]), and a private folder in a place others can write in ([`PrivateDir`]).

mod child;
mod connections;
pub mod output;
mod private_dir;
mod shares;

pub use child::{
    Signal, output_at_most, output_within, printing_within, signal_group, status_within, wait_within,
};
pub use connections::{Answer, answer_each};
pub use private_dir::PrivateDir;
pub use shares::{Place, Shares};
