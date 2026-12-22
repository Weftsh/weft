//! When the control plane is asked to stop: SIGTERM, as systemd stops a service (and a container's runtime stops its
//! container), or SIGINT, as a terminal does. Either one stops it gracefully: what is in flight is answered, held
//! claims at once, and it leaves with status 0. Before, it waited for SIGINT alone, so systemd's SIGTERM killed it
//! where it stood, mid-request.

use std::future::pending;

use tokio::signal::unix::{Signal, SignalKind, signal};

/// Waits for SIGTERM or SIGINT, either of them heard from this call on: before the wait is first looked at, and so
/// before a caller is told where to connect. A handler that cannot be installed waits for ever, so the control plane
/// runs until it is killed rather than stopping at once.
pub fn signalled() -> impl Future<Output = ()> {
    let (terminated, interrupted) = (signal(SignalKind::terminate()), signal(SignalKind::interrupt()));
    async move {
        tokio::select! {
            () = heard(terminated) => {}
            () = heard(interrupted) => {}
        }
    }
}

async fn heard(signal: std::io::Result<Signal>) {
    match signal {
        Ok(mut signal) => {
            signal.recv().await;
        }
        Err(_) => pending().await,
    }
}

#[cfg(test)]
mod tests {
    use rustix::process::{Signal, getpid, kill_process};

    use super::signalled;

    #[tokio::test]
    async fn hears_a_stop_that_comes_before_it_is_waited_for() {
        // Heard only once it was waited for, this signal ended the process.
        let stopping = signalled();
        kill_process(getpid(), Signal::TERM).unwrap();
        stopping.await;
    }
}
