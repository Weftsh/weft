//! The relay's own count, held to a known number of messages.

use super::*;

/// The second of two connections the pool keeps is given back only after a call had the first.
#[tokio::test]
async fn a_connection_the_pool_is_still_opening_is_waited_for() {
    let relay = Relay::to(&new_database("kept").await).await;
    // ast-grep-ignore: test-limit-counts-a-halt (no wait: one look)
    let all_given_back = async || timeout(Duration::ZERO, relay.all_given_back(2)).await.is_ok();
    let (mut first, mut second) = (Client::connect(&relay.url).await, Client::connect(&relay.url).await);
    let opening = format!("\0{OPENING}\0\0\0");
    let ten = "\0\0\0\0\0\x01\0\0\0\x0210\0\0";
    for _ in 0..2 {
        for client in [&mut first, &mut second] {
            client.send(&[(b'P', &opening), (b'B', ten), (b'E', "\0\0\0\0\0"), (b'S', "")]).await;
        }
    }
    let ping = [(b'S', "")];
    for _ in 0..GIVEN_BACK_WITH {
        first.send(&ping).await;
    }
    first.send(&[(b'Q', "SELECT 1\0")]).await;
    first.send(&ping).await;
    for _ in 0..GIVEN_BACK_WITH {
        assert!(!all_given_back().await, "the second is not back yet");
        second.send(&ping).await;
    }
    assert!(all_given_back().await);
    second.send(&[(b'Q', "SELECT 1\0")]).await;
    assert!(!all_given_back().await, "a call has the second");
}

/// Two statements prepared, one of them run three times, a transaction of one more, and two pings between them.
#[tokio::test]
async fn a_known_number_of_statements_gives_that_number() {
    let relay = Relay::to(&new_database("relay").await).await;
    let mut client = Client::connect(&relay.url).await;
    client.send(&[(b'P', &format!("last\0{OPENING}\0\0\0")), (b'S', "")]).await;
    let ten = "\0last\0\0\0\0\x01\0\0\0\x0210\0\0";
    for statement in ["first\0SELECT 0\0\0\0", "second\0SELECT 0\0\0\0"] {
        client.send(&[(b'B', ten), (b'E', "\0\0\0\0\0"), (b'S', "")]).await;
        assert_eq!(relay.take(), Counted::default(), "what opens a connection is no call's");
        client.send(&[(b'P', statement), (b'S', "")]).await;
    }
    assert_eq!(relay.take().trips.len(), 1, "the second was prepared once it was open");

    let run = |statement: &str| format!("\0{statement}\0\0\0\0\0\0\0");
    let (one, two) = (run("one"), run("two"));
    let ask = |statement| [(b'B', statement), (b'E', "\0\0\0\0\0"), (b'C', "P\0"), (b'S', "")];
    client.send(&[(b'P', "one\0SELECT  1,\n 'one'\0\0\0"), (b'D', "Sone\0"), (b'S', "")]).await;
    for _ in 0..3 {
        client.send(&ask(&one)).await;
    }
    client.send(&[(b'S', "")]).await;
    client.send(&[(b'Q', "BEGIN\0")]).await;
    client.send(&[(b'P', "two\0SELECT 2\0\0\0"), (b'S', "")]).await;
    client.send(&ask(&two)).await;
    client.send(&[(b'Q', "COMMIT\0")]).await;
    client.send(&[(b'S', "")]).await;
    client.send(&[(b'C', "Sone\0"), (b'S', "")]).await;

    let ran = |words: &str| Trip::Ran(words.to_owned());
    let prepared = |words: &str| Trip::Prepared(words.to_owned());
    let one = "SELECT 1, 'one'";
    let mut trips = vec![prepared(one), ran(one), ran(one), ran(one), ran("BEGIN")];
    trips.extend([prepared("SELECT 2"), ran("SELECT 2"), ran("COMMIT"), Trip::Other]);
    assert_eq!(relay.take(), Counted { trips, pings: 2 });
    assert_eq!(relay.take(), Counted::default(), "each trip is counted once");
    assert_eq!(relay.longest(), 6, "from the second statement prepared to the first ping");
}
