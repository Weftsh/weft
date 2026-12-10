//! When the control plane is asked to stop: SIGTERM, as systemd stops a service (and a container's runtime stops its
//! container), or SIGINT, as a terminal does. Either one stops it gracefully: what is in flight is answered, held
//! claims at once, and it leaves with status 0. Before, it waited for SIGINT alone, so systemd's SIGTERM killed it
//! where it stood, mid-request.

use std::future::pending;

use tokio::signal::unix::{SignalKind, signal};

/// Waits for SIGTERM or SIGINT. A handler that cannot be installed waits for ever, so the control plane runs until it
/// is killed rather than stopping at once.
pub async fn signalled() {
    let interrupted = async {
        if tokio::signal::ctrl_c().await.is_err() {
            pending::<()>().await;
        }
    };
    let terminated = async {
        match signal(SignalKind::terminate()) {
            Ok(mut terminate) => {
                terminate.recv().await;
            }
            Err(_) => pending::<()>().await,
        }
    };
    tokio::select! {
        () = interrupted => {}
        () = terminated => {}
    }
}
