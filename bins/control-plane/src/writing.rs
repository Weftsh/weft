//! Whether a request had begun to change something when it failed (decision 0031). An idempotency key is given back for
//! a retry only after a request that changed nothing, and no status says so: a rollback whose answer could not be read
//! back is a 503 as one that never began is. A handler does what must not be done twice inside `writing`, the last
//! thing it does that can fail; the layer that holds the key asks `watched` whether it got there.

use std::cell::Cell;
use std::future::Future;

tokio::task_local! {
    static BEGUN: Cell<bool>;
}

/// The operations that do again what they did when they are asked again, where a second one is not wanted: a deploy, a
/// move of production (someone may have moved it since), a job, a command, a server that is paid for or listed. A debug
/// build refuses to let one of them succeed outside `writing`, so each test and feature that asks for one holds its
/// handler to it.
///
/// Others do more each time as well, and are finished or made good by being asked again, so a failure gives their key
/// back whatever they changed: a variable's value, a server's install or its keys; and a token, a link, an upload's
/// address or an export, of which a lost answer held the only copy.
pub(crate) const ONCE: [&str; 7] = [
    "deployments.create",
    "deployments.promote",
    "projects.rollback",
    "jobs.enqueue",
    "runs.create",
    "servers.create",
    "servers.connect",
];

/// Does the one write of a request: from here on, a failure may have changed something.
pub(crate) async fn writing<T>(write: impl Future<Output = T>) -> T {
    // Outside a watched request (a loop, a test of a handler alone) nobody holds a key.
    let _ = BEGUN.try_with(|begun| begun.set(true));
    write.await
}

/// What `request` gives, and whether it got as far as `writing`.
pub(crate) async fn watched<T>(request: impl Future<Output = T>) -> (T, bool) {
    BEGUN
        .scope(Cell::new(false), async {
            let given = request.await;
            (given, BEGUN.with(Cell::get))
        })
        .await
}

#[cfg(test)]
mod tests {
    use weft_contracts::OPERATIONS;

    use super::*;

    #[test]
    fn every_operation_done_once_is_a_write_in_the_contract() {
        for id in ONCE {
            let op = OPERATIONS.iter().find(|op| op.id == id);
            assert!(op.is_some_and(|op| op.method != weft_contracts::Method::Get), "{id}");
        }
    }

    #[tokio::test]
    async fn one_request_s_write_is_not_another_s() {
        assert_eq!(watched(async { 1 }).await, (1, false));
        let both = tokio::join!(watched(writing(async { 2 })), watched(async { 3 }));
        assert_eq!(both, ((2, true), (3, false)));
    }
}
