//! What the adapters and bins share of the operating system they run on, so each of these has one home: a private
//! folder in a place others can write in ([`PrivateDir`]).

mod private_dir;

pub use private_dir::PrivateDir;
