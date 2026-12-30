use super::*;
use proptest::prelude::*;

const MINUTE: u64 = 60;
const DAY: u64 = 24 * 60 * MINUTE;
const GUESSER: &str = "203.0.113.7";

fn ip(text: &str) -> IpAddr {
    text.parse().unwrap()
}

/// `seconds` into a day in 2026.
fn at(seconds: u64) -> Timestamp {
    Timestamp::from_millis(1_796_220_000_000).plus(Duration::from_secs(seconds))
}

/// Fails from `from` at each of `seconds`, and says what the last one answered. None before it may block.
fn fails(guesses: &mut Guesses, from: &str, seconds: &[u64]) -> Option<Block> {
    let (last, before) = seconds.split_last().unwrap();
    for &second in before {
        assert_eq!(guesses.failed(ip(from), at(second)), None, "{from} at {second}");
    }
    guesses.failed(ip(from), at(*last))
}

fn block(address: &str, until: u64) -> Option<Block> {
    Some(Block { address: IpNet::parse(address).unwrap(), until: at(until) })
}

#[test]
fn five_failures_within_ten_minutes_block_an_address_for_ten_minutes() {
    let mut guesses = Guesses::default();
    assert_eq!(fails(&mut guesses, GUESSER, &[0, 1, 2, 10 * MINUTE]), None, "four");
    assert_eq!(fails(&mut guesses, GUESSER, &[10 * MINUTE]), block(GUESSER, 20 * MINUTE));
}

#[test]
fn five_failures_over_eleven_minutes_block_nothing() {
    let mut guesses = Guesses::default();
    assert_eq!(fails(&mut guesses, GUESSER, &[0, 3 * MINUTE, 6 * MINUTE, 9 * MINUTE, 11 * MINUTE]), None);
    assert_eq!(fails(&mut guesses, GUESSER, &[12 * MINUTE]), block(GUESSER, 22 * MINUTE), "from 3 to 12");
}

#[test]
fn failures_from_several_addresses_are_not_added_up() {
    let mut guesses = Guesses::default();
    for host in 1..=20 {
        assert_eq!(guesses.failed(ip(&format!("203.0.113.{host}")), at(host)), None);
    }
}

#[test]
fn more_failures_change_nothing_while_blocked_and_five_new_ones_block_again() {
    let mut guesses = Guesses::default();
    assert_eq!(fails(&mut guesses, GUESSER, &[0; 5]), block(GUESSER, 10 * MINUTE));
    assert_eq!(fails(&mut guesses, GUESSER, &[9 * MINUTE; 7]), None);
    assert_eq!((guesses.blocks(at(10 * MINUTE - 1)).len(), guesses.blocks(at(10 * MINUTE)).len()), (1, 0));
    assert_eq!(fails(&mut guesses, GUESSER, &[10 * MINUTE; 5]), block(GUESSER, 20 * MINUTE));
}

#[test]
fn an_ipv6_address_counts_and_is_blocked_as_its_64() {
    let mut guesses = Guesses::default();
    for host in 1..=4 {
        assert_eq!(guesses.failed(ip(&format!("2001:db8:1:2:{host}::1")), at(host)), None);
    }
    assert_eq!(fails(&mut guesses, "2001:db8:1:3::1", &[5]), None, "the next /64");
    assert_eq!(fails(&mut guesses, "2001:db8:1:2:ffff::9", &[5]), block("2001:db8:1:2::/64", 605));

    guesses.signed_in(ip("2001:db8:1:4::1"), at(6));
    assert_eq!(fails(&mut guesses, "2001:db8:1:4:aaaa::2", &[7; 9]), None, "signed in from the same /64");
}

#[test]
fn an_ipv4_address_written_as_ipv6_counts_as_ipv4() {
    let mut guesses = Guesses::default();
    assert_eq!(fails(&mut guesses, GUESSER, &[0, 1]), None);
    assert_eq!(fails(&mut guesses, "::ffff:203.0.113.7", &[2, 3, 4]), block(GUESSER, 604));

    guesses.signed_in(ip("::ffff:198.51.100.1"), at(5));
    assert_eq!(fails(&mut guesses, "198.51.100.1", &[6; 9]), None);
}

#[test]
fn an_address_somebody_signed_in_from_is_not_blocked_for_seven_days() {
    let mut guesses = Guesses::default();
    guesses.signed_in(ip(GUESSER), at(0));
    assert_eq!(fails(&mut guesses, GUESSER, &[1; 50]), None);
    assert_eq!(fails(&mut guesses, GUESSER, &[7 * DAY; 50]), None);
    assert_eq!(fails(&mut guesses, GUESSER, &[7 * DAY + 1; 5]), block(GUESSER, 7 * DAY + 601));

    guesses.signed_in(ip(GUESSER), at(8 * DAY));
    assert_eq!(fails(&mut guesses, GUESSER, &[15 * DAY; 50]), None, "seven days from the last sign-in");
}

#[test]
fn a_sign_in_ends_the_block_of_its_address_and_no_other() {
    let mut guesses = Guesses::default();
    let other = fails(&mut guesses, "198.51.100.1", &[0; 5]).unwrap();
    fails(&mut guesses, GUESSER, &[0; 5]).unwrap();
    fails(&mut guesses, "2001:db8:1:2::1", &[0; 5]).unwrap();
    guesses.signed_in(ip(GUESSER), at(1));
    guesses.signed_in(ip("2001:db8:1:2::9"), at(1));
    assert_eq!(guesses.blocks(at(1)), [other]);
    assert_eq!(fails(&mut guesses, GUESSER, &[2; 9]), None);
}

#[test]
fn loopback_is_never_blocked() {
    for loopback in ["127.0.0.1", "127.255.255.254", "::ffff:127.0.0.1"] {
        assert_eq!(fails(&mut Guesses::default(), loopback, &[0; 50]), None, "{loopback}");
    }
}

/// By itself, since what it counts as (`::`, its /64) is no loopback address.
#[test]
fn ipv6_loopback_is_never_blocked() {
    assert_eq!(fails(&mut Guesses::default(), "::1", &[0; 50]), None);
}

#[test]
fn nothing_that_shares_a_64_with_ipv6_loopback_is_blocked() {
    assert_eq!(fails(&mut Guesses::default(), "::2", &[0; 50]), None, "a block of ::/64 holds ::1");
}

#[test]
fn more_guessers_than_are_remembered_do_not_make_a_known_address_unknown() {
    let mut guesses = Guesses::default();
    guesses.signed_in(ip(GUESSER), at(0));
    assert_eq!(fails(&mut guesses, "198.51.100.1", &[0; 4]), None);
    for host in 0..=u32::try_from(MOST_GUESSERS).unwrap() {
        let from = IpAddr::V4((0x0a00_0000 + host).into());
        assert!((0..5).filter_map(|_| guesses.failed(from, at(1))).count() == 1, "{from}");
    }
    assert_eq!(guesses.guessers.entries.len(), MOST_GUESSERS);
    assert_eq!(guesses.blocks(at(2)).len(), MOST_GUESSERS);
    assert_eq!(fails(&mut guesses, "198.51.100.1", &[2]), None, "the oldest went first, its four forgotten");
    assert_eq!(fails(&mut guesses, GUESSER, &[2; 50]), None);
}

#[test]
fn past_the_limit_the_sign_in_told_of_longest_ago_is_forgotten_first() {
    let mut guesses = Guesses::default();
    let from = |host: usize| IpAddr::V4((0x0a00_0000 + u32::try_from(host).unwrap()).into());
    // The clock is set back after the first: what is told of last stays, whatever its time.
    for host in 0..MOST_KNOWN {
        guesses.signed_in(from(host), at(if host == 0 { DAY } else { 0 }));
    }
    guesses.signed_in(from(1), at(1));
    guesses.signed_in(from(MOST_KNOWN), at(0));
    guesses.signed_in(from(MOST_KNOWN + 1), at(0));
    assert_eq!(guesses.known.entries.len(), MOST_KNOWN);
    let mut blocked = |host| fails(&mut guesses, &from(host).to_string(), &[2; 5]).is_some();
    assert!(blocked(0) && blocked(2), "the two told of longest ago");
    assert!(!blocked(1) && !blocked(3) && !blocked(MOST_KNOWN) && !blocked(MOST_KNOWN + 1));
}

#[test]
fn it_says_which_addresses_are_blocked_and_until_when() {
    let mut guesses = Guesses::default();
    assert_eq!(guesses.blocks(at(0)).len(), 0);
    fails(&mut guesses, GUESSER, &[0; 5]);
    fails(&mut guesses, "2001:db8::1", &[MINUTE; 5]);
    fails(&mut guesses, "198.51.100.1", &[MINUTE; 4]);
    let counts = [MINUTE, 10 * MINUTE, 11 * MINUTE].map(|second| guesses.blocks(at(second)).len());
    assert_eq!(counts, [2, 1, 0]);
    assert_eq!(guesses.blocks(at(10 * MINUTE)).first().copied(), block("2001:db8::/64", 11 * MINUTE));
}

#[test]
fn a_clock_set_back_blocks_nobody_for_fewer_than_five_failures() {
    let mut guesses = Guesses::default();
    assert_eq!(fails(&mut guesses, GUESSER, &[DAY, DAY, DAY, DAY, 0, 0, 0, 0]), None, "four, and four again");
    assert_eq!(fails(&mut guesses, GUESSER, &[0]), block(GUESSER, 600));
    assert_eq!(guesses.failed(ip(GUESSER), Timestamp::from_millis(0)), None);
    assert_eq!(guesses.blocks(Timestamp::from_millis(0)).len(), 0, "a block from before that is over");

    guesses.signed_in(ip("198.51.100.1"), at(8 * DAY));
    guesses.signed_in(ip("198.51.100.1"), at(0));
    assert_eq!(fails(&mut guesses, "198.51.100.1", &[1; 9]), None);
    assert_eq!(fails(&mut guesses, "198.51.100.1", &[10 * DAY; 9]), None, "the later sign-in counts");
}

#[test]
fn the_end_of_time_is_no_panic() {
    let mut guesses = Guesses::default();
    let end = Timestamp::from_millis(u64::MAX);
    let last = (0..5).filter_map(|_| guesses.failed(ip(GUESSER), end)).last();
    assert_eq!(last.map(|block| block.until), Some(end));
}

/// Few addresses, so that they meet: loopback's spellings, two of one /64, one IPv4 address written twice.
const ADDRESSES: [&str; 9] = [
    "127.0.0.1",
    "127.8.8.8",
    "::1",
    "::2",
    "::ffff:127.0.0.1",
    "2001:db8::1",
    "2001:db8::2:1",
    GUESSER,
    "::ffff:203.0.113.7",
];

/// How far the clock goes from one line to the next, in seconds: mostly on by a little, now and then by days, or back.
fn step() -> impl Strategy<Value = i64> {
    let days = i64::try_from(8 * DAY).unwrap();
    prop_oneof![16 => 0i64..90, 1 => -900i64..900, 1 => -days..days]
}

proptest! {
    #![proptest_config(ProptestConfig::with_cases(2_000))]

    #[test]
    fn no_block_names_loopback_or_who_signed_in_or_fewer_than_five_failures(
        lines in prop::collection::vec((0..ADDRESSES.len(), prop::bool::weighted(0.03), step()), 1..120),
    ) {
        let mut guesses = Guesses::default();
        let mut now = i64::try_from(30 * DAY).unwrap();
        let (mut sign_ins, mut failures) = (Vec::new(), Vec::new());
        for (address, signed_in, step) in lines {
            now = (now + step).max(0);
            let (from, time) = (ip(ADDRESSES[address]), at(now.unsigned_abs()));
            if signed_in {
                guesses.signed_in(from, time);
                sign_ins.push((from, time));
                continue;
            }
            failures.push((from, time));
            let Some(Block { address, until }) = guesses.failed(from, time) else { continue };
            prop_assert_eq!(until, time.plus(BLOCK_LENGTH));
            prop_assert!(address.contains(from));
            prop_assert!(!address.contains(ip("::1")) && !address.contains(ip("127.0.0.1")), "{}", address);
            let known = |(who, when): &(IpAddr, Timestamp)| {
                address.contains(*who) && *when <= time && time.since(*when) <= KNOWN_FOR
            };
            prop_assert!(!sign_ins.iter().any(known), "{} signed in", address);
            let counted = failures.iter().filter(|(who, when)| address.contains(*who) && near(*when, time));
            prop_assert!(counted.count() >= GUESSES, "{} failed fewer times", address);
            failures.retain(|(who, _)| !address.contains(*who));
        }
    }
}
