//! The threads meant to last as long as their process, started here and nowhere else (the Rust rule pack's
//! `lasting-thread-nobody-watches`): each says what happens when it ends, because one that ends alone leaves its process
//! running with that part of it gone, and systemd starts again only a process that ends.

use std::io::Result;
use std::thread::{Builder, JoinHandle};

/// Calls what it holds as it is dropped: when the thread's work returns, and when it panics.
struct Ended<F: FnOnce()>(Option<F>);

impl<F: FnOnce()> Drop for Ended<F> {
    fn drop(&mut self) {
        if let Some(ended) = self.0.take() {
            ended();
        }
    }
}

/// Runs `work`, meant to last as long as the process, on a thread called `name`, and calls `ended` there once it ends,
/// whether it returned or panicked. Fails when the thread cannot be started, and calls nothing.
pub(crate) fn lasting(
    name: &str,
    work: impl FnOnce() + Send + 'static,
    ended: impl FnOnce() + Send + 'static,
) -> Result<JoinHandle<()>> {
    Builder::new().name(name.to_owned()).spawn(move || {
        let _ended = Ended(Some(ended));
        work();
    })
}

#[cfg(test)]
mod tests {
    use std::sync::mpsc::channel;

    use super::*;

    #[test]
    fn says_when_its_work_returned_and_when_it_panicked() {
        let (tell, told) = channel();
        let returned = tell.clone();
        lasting("returns", || (), move || returned.send("returned").unwrap()).unwrap().join().unwrap();
        // What `eprintln!` does once the disk its output goes to is full.
        let dies = || std::panic::resume_unwind(Box::new("failed printing to stderr"));
        lasting("dies", dies, move || tell.send("died").unwrap()).unwrap().join().unwrap_err();
        assert_eq!(told.iter().collect::<Vec<_>>(), ["returned", "died"]);
    }
}
