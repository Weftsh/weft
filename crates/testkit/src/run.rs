//! Running async tests without a runtime, and scratch directories that clean up after themselves.

use std::future::Future;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicU64, Ordering};
use std::task::{Context, Poll, Waker};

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

/// Waits until `done` holds, letting other tasks on the runtime run meanwhile (an adapter's listener, say); fails
/// the test, naming `what`, if it has not held after ten seconds.
pub(crate) async fn eventually(what: &str, done: impl Fn() -> bool) {
    let deadline = std::time::Instant::now() + std::time::Duration::from_secs(10);
    while !done() {
        assert!(std::time::Instant::now() < deadline, "waited ten seconds for {what}");
        YieldOnce(false).await;
    }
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

/// A fresh directory under the system temp dir, removed when dropped.
#[derive(Debug)]
pub struct TempDir(PathBuf);

impl TempDir {
    pub fn new(label: &str) -> Self {
        static NEXT: AtomicU64 = AtomicU64::new(0);
        let n = NEXT.fetch_add(1, Ordering::Relaxed);
        let path = std::env::temp_dir().join(format!("weft-{label}-{}-{n}", std::process::id()));
        let _ = std::fs::remove_dir_all(&path);
        std::fs::create_dir_all(&path).expect("create a temp dir");
        Self(path)
    }

    pub fn path(&self) -> &Path {
        &self.0
    }
}

impl Drop for TempDir {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.0);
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
