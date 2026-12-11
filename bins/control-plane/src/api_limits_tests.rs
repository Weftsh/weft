use std::sync::{Arc, Barrier};

use super::*;

fn read(pairs: &[(&str, &str)]) -> Result<ApiLimits, ConfigError> {
    let pairs: Vec<(String, String)> =
        pairs.iter().map(|(k, v)| ((*k).to_owned(), (*v).to_owned())).collect();
    api_limits(&|name: &str| pairs.iter().find(|(k, _)| k == name).map(|(_, v)| v.clone()))
}

fn rate(requests: u32, seconds: u64) -> Option<RateLimit> {
    Some(RateLimit::new(requests, seconds).unwrap())
}

#[test]
fn holds_every_caller_team_app_and_server_unless_the_operator_says_otherwise() {
    let held = ApiLimits {
        caller: rate(1_200, 60),
        team: rate(6_000, 60),
        app: rate(6_000, 60),
        server: rate(6_000, 60),
    };
    assert_eq!(read(&[]), Ok(held));
    assert_eq!(read(&[("WEFT_API_LIMIT", " ")]), Ok(held));
}

#[test]
fn reads_each_as_requests_in_seconds_or_off() {
    let read = read(&[
        ("WEFT_API_LIMIT", "5/60"),
        ("WEFT_TEAM_API_LIMIT", "OFF"),
        ("WEFT_APP_API_LIMIT", "50/10"),
        ("WEFT_SERVER_API_LIMIT", " 100 / 1 "),
    ]);
    let held = ApiLimits { caller: rate(5, 60), team: None, app: rate(50, 10), server: rate(100, 1) };
    assert_eq!(read, Ok(held));
}

#[test]
fn refuses_a_value_it_cannot_read_by_naming_the_setting() {
    let names = ["WEFT_API_LIMIT", "WEFT_TEAM_API_LIMIT", "WEFT_APP_API_LIMIT", "WEFT_SERVER_API_LIMIT"];
    for (bad, name) in ["5", "0/60", "5/0", "ten/60", "5/60s", "-1/60", "on", "5/86401"]
        .into_iter()
        .zip(names.into_iter().cycle())
    {
        let refused = read(&[(name, bad)]).unwrap_err();
        assert_eq!(refused, ConfigError::BadLimit(name, bad.to_owned()));
        assert!(refused.to_string().starts_with(name), "{refused}");
    }
}

#[test]
fn says_what_it_takes_as_it_starts() {
    assert_eq!(
        ApiLimits::default().said(),
        "the API takes 1200 a minute from each person and agent token, 6000 a minute from each team's people and \
         agent tokens together, 6000 a minute from each app's own key and 6000 a minute from each server's agent \
         (decision 0184)"
    );
    let some = ApiLimits { caller: rate(5, 90), team: None, app: None, server: rate(10, 1) };
    assert_eq!(
        some.said(),
        "the API takes 5 in 90 seconds from each person and agent token, any number from each team's people and \
         agent tokens together, any number from each app's own key and 10 a second from each server's agent \
         (decision 0184)"
    );
    assert_eq!(rate_words(&rate(3, 3_600).unwrap()), "3 an hour");
    assert_eq!(rate_words(&rate(3, 86_400).unwrap()), "3 a day");
}

#[test]
fn lets_through_exactly_the_burst_of_requests_made_at_once() {
    let counts = Arc::new(ApiCounts::default());
    let limit = rate(10, 60).unwrap();
    let now = Timestamp::from_millis(1_000_000);
    let start = Arc::new(Barrier::new(64));
    let threads: Vec<_> = (0..64)
        .map(|_| {
            let (counts, start) = (Arc::clone(&counts), Arc::clone(&start));
            std::thread::spawn(move || {
                start.wait();
                counts.take("member:ada".to_owned(), &limit, now).is_ok()
            })
        })
        .collect();
    let let_through =
        threads.into_iter().map(|thread| thread.join().unwrap()).filter(|let_through| *let_through).count();
    assert_eq!(let_through, 10);
}

#[test]
fn counts_each_key_apart_and_lets_a_caller_through_again_once_its_time_has_come() {
    let counts = ApiCounts::default();
    let limit = rate(2, 60).unwrap();
    let now = Timestamp::from_millis(1_000_000);
    assert!(counts.take("member:ada".to_owned(), &limit, now).is_ok());
    assert!(counts.take("member:ada".to_owned(), &limit, now).is_ok());
    let wait = counts.take("member:ada".to_owned(), &limit, now).unwrap_err();
    assert_eq!(wait, Duration::from_secs(30));
    assert!(counts.take("member:grace".to_owned(), &limit, now).is_ok());
    assert!(counts.take("member:ada".to_owned(), &limit, now.plus(wait)).is_ok());
}
