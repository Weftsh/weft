//! Running async tests without a runtime, and expanding a contract's cases into tests.

use std::future::Future;
use std::task::{Context, Poll, Waker};
use std::time::Duration;

use crate::time_that_ran::Limit;

/// Drives a future that needs no reactor (fakes, std::fs) to completion on this thread.
pub fn block_on<F: Future>(future: F) -> F::Output {
    let mut future = std::pin::pin!(future);
    let mut cx = Context::from_waker(Waker::noop());
    loop {
        if let Poll::Ready(output) = future.as_mut().poll(&mut cx) {
            return output;
        }
        std::thread::yield_now();
    }
}

/// Runs every future at once, as far as the executor lets them, and gives back what each came to, in order: a
/// store's guarantees under contention are tested with it.
pub async fn all_at_once<F: Future>(futures: Vec<F>) -> Vec<F::Output> {
    let mut futures: Vec<_> = futures.into_iter().map(Box::pin).collect();
    let mut outputs: Vec<Option<F::Output>> = futures.iter().map(|_| None).collect();
    std::future::poll_fn(|cx| {
        let mut waiting = false;
        for (future, output) in futures.iter_mut().zip(outputs.iter_mut()) {
            if output.is_none() {
                match future.as_mut().poll(cx) {
                    Poll::Ready(done) => *output = Some(done),
                    Poll::Pending => waiting = true,
                }
            }
        }
        if waiting { Poll::Pending } else { Poll::Ready(()) }
    })
    .await;
    outputs.into_iter().map(|output| output.expect("every future finished")).collect()
}

/// Waits until `done` holds, letting other tasks on the runtime run meanwhile (an adapter's listener, say); fails
/// the test, naming `what`, if it has not held after ten seconds.
pub(crate) async fn eventually(what: &str, done: impl Fn() -> bool) {
    let limit = Limit::of_real_time(Duration::from_secs(10));
    while !done() {
        assert!(!limit.is_over(), "waited ten seconds for {what}");
        YieldOnce(false).await;
    }
}

/// Drives `loops`, which never ends, for as long as `done` takes, and answers what that came to; fails the test if
/// `loops` ends first.
pub(crate) async fn beside<T>(
    mut loops: impl Future<Output = ()> + Unpin,
    done: impl Future<Output = T>,
) -> T {
    let mut done = std::pin::pin!(done);
    std::future::poll_fn(|cx| {
        assert!(std::pin::Pin::new(&mut loops).poll(cx).is_pending(), "a loop meant to last ended");
        done.as_mut().poll(cx)
    })
    .await
}

/// Pending once, waking itself at once: gives the executor a turn.
struct YieldOnce(bool);

impl Future for YieldOnce {
    type Output = ();

    fn poll(mut self: std::pin::Pin<&mut Self>, cx: &mut Context<'_>) -> Poll<()> {
        if self.0 {
            return Poll::Ready(());
        }
        self.0 = true;
        cx.waker().wake_by_ref();
        Poll::Pending
    }
}

/// Expands one `#[test]` per contract case. Used by every `*_contract!` macro:
/// `sync <(store, guard) expr>` for stores that need no reactor, or
/// `async <future of (store, guard)>, <runner>` for adapters that need a runtime (the runner drives a future to
/// completion on one, and the store is built inside it, on the runtime it will use).
#[macro_export]
macro_rules! __contract_cases {
    ($module:ident; sync $make:expr; $($case:ident),+) => {
        $(
            #[test]
            fn $case() {
                let (store, _guard) = $make;
                $crate::block_on($crate::$module::$case(&store));
            }
        )+
    };
    ($module:ident; async $make:expr, $run:path; $($case:ident),+) => {
        $(
            #[test]
            fn $case() {
                $run(async {
                    let (store, _guard) = $make.await;
                    $crate::$module::$case(&store).await;
                });
            }
        )+
    };
}
