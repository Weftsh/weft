//! How far a request got with changing something (decision 0031). An idempotency key is given back for a retry only
//! after a request that changed nothing, and no status says so: a rollback whose answer could not be read back is a 503
//! as one that never began is. A handler does what must not be done twice inside `writing`, the last thing it does that
//! can fail; the layer that holds the key asks `watched` how far it got.

use std::cell::Cell;
use std::future::Future;

use weft_application::Wrote;

tokio::task_local! {
    static GOT: Cell<Wrote>;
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

/// Does the one write of a request: from here on, a failure may have changed something. What it refuses, it refuses
/// having changed nothing.
pub(crate) async fn writing<T, E>(write: impl Future<Output = Result<T, E>>) -> Result<T, E> {
    got(Wrote::Begun);
    let given = write.await;
    if given.is_ok() {
        got(Wrote::Done);
    }
    given
}

/// Never back: a write that is done stays done, whatever the next one comes to.
fn got(as_far_as: Wrote) {
    // Outside a watched request (a loop, a test of a handler alone) nobody holds a key.
    let _ = GOT.try_with(|got| got.set(got.get().max(as_far_as)));
}

/// What `request` gives, and how far it got with `writing`.
pub(crate) async fn watched<T>(request: impl Future<Output = T>) -> (T, Wrote) {
    GOT.scope(Cell::new(Wrote::Nothing), async {
        let given = request.await;
        (given, GOT.with(Cell::get))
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
        assert_eq!(watched(async { 1 }).await, (1, Wrote::Nothing));
        let both = tokio::join!(watched(writing(async { Ok::<_, ()>(2) })), watched(async { 3 }));
        assert_eq!(both, ((Ok(2), Wrote::Done), (3, Wrote::Nothing)));
    }

    #[tokio::test]
    async fn a_write_refused_was_only_begun_and_one_done_before_it_stays_done() {
        let refused = async || writing(async { Err::<(), _>("no") }).await;
        assert_eq!(watched(refused()).await, (Err("no"), Wrote::Begun));
        let after = async {
            writing(async { Ok::<_, ()>(()) }).await.unwrap();
            // ast-grep-ignore: fails-after-the-write (what this does to the key is what is tested)
            refused().await
        };
        assert_eq!(watched(after).await, (Err("no"), Wrote::Done));
    }
}
