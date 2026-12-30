use tokio::sync::Barrier;
use tracing::instrument::WithSubscriber;
use tracing_subscriber::layer::SubscriberExt;

use super::*;

fn counts() -> impl Subscriber + Send + Sync {
    tracing_subscriber::registry().with(statements())
}

/// A statement as sqlx 0.9 tells of it, that took `seconds`.
fn statement(seconds: f64) {
    let rows_returned = 1_u64;
    tracing::debug!(target: "sqlx::query", summary = "SELECT", rows_returned, elapsed_secs = seconds);
}

#[tokio::test]
async fn a_slow_call_and_a_quick_one_beside_it_each_count_their_own() {
    // Each waits for the other between its statements, so that they are truly under way at once.
    let turn = Barrier::new(2);
    let call = async |seconds: [f64; 2]| {
        for seconds in seconds {
            turn.wait().await;
            statement(seconds);
        }
        turn.wait().await;
    };
    let both = async { tokio::join!(counted(call([2.0, 3.0])), counted(call([0.001, 0.002]))) };
    let (((), slow), ((), quick)) = weft_testkit::heard_through(counts(), both).await;
    assert_eq!((slow.statements, slow.time), (2, Duration::from_secs(5)));
    assert_eq!((quick.statements, quick.time), (2, Duration::from_millis(3)));
}

#[tokio::test]
async fn what_a_call_leaves_running_is_neither_counted_nor_waited_for() {
    let (go, told) = tokio::sync::oneshot::channel::<()>();
    let (done, finished) = tokio::sync::oneshot::channel();
    let call = async {
        statement(0.001);
        crate::loops::aside(
            async move {
                told.await.unwrap();
                statement(9.0);
                done.send(()).unwrap();
            }
            .with_current_subscriber(),
        );
    };
    let ((), waited) = weft_testkit::heard_through(counts(), counted(call)).await;
    assert_eq!((waited.statements, waited.time), (1, Duration::from_millis(1)));
    // It had not even begun when the call had its answer.
    go.send(()).unwrap();
    finished.await.unwrap();
}

#[test]
fn says_tenths_of_a_millisecond_on_the_answer_and_whole_ones_on_the_event() {
    let waited = Waited { statements: 3, time: Duration::from_micros(4_560) };
    let total = Duration::from_micros(12_340);
    assert_eq!(header(total, waited), "total;dur=12.3, db;dur=4.6;desc=\"3 statements\"");
    let numbers = numbers(total, waited);
    let numbers: Vec<_> = numbers.iter().map(|(name, number)| (name.as_str(), *number)).collect();
    assert_eq!(numbers, [("database_ms", 5), ("database_statements", 3), ("took_ms", 12)]);
}
