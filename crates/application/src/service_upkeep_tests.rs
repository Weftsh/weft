use weft_domain::marketplace::TRANSITIONS;

use super::ServiceBar::{CannotStart, Filled, NoRoom};
use super::ServiceKnown::{GivenUp, Listened, NeverListened};
use super::ServiceNews::{Ended, Fetched, Fetching, Listens, NotFetched, Nothing, Runs};
use super::ServiceStatus::{Failed, Provisioning, Running, Stopped};
use super::ServiceTodo::{GiveUp, Leave, Start, Wait};
use super::*;

const MINUTE: u64 = 60;
const FULL: Option<ServiceBar<'static>> = Some(NoRoom("the disk is 97% full"));
const FILLED: Option<ServiceBar<'static>> = Some(Filled("it was filling the disk"));
const LOCKED: Option<ServiceBar<'static>> = Some(CannotStart("its password no longer opens"));

/// One service, and a clock that only the test moves.
#[derive(Debug, Clone)]
struct Service {
    upkeep: ServiceUpkeep,
    now: Timestamp,
}

impl Service {
    fn new(known: ServiceKnown) -> Self {
        let now = Timestamp::from_millis(1_000_000);
        Self { upkeep: ServiceUpkeep::new(known, now), now }
    }

    fn after(&mut self, seconds: u64, news: ServiceNews<'_>, bar: Option<ServiceBar<'_>>) -> ServiceNext {
        self.now = self.now.plus(Duration::from_secs(seconds));
        self.upkeep.next(news, bar, self.now)
    }

    fn hears(&mut self, seconds: u64, news: ServiceNews<'_>) -> ServiceNext {
        self.after(seconds, news, None)
    }

    /// It ends now: how many seconds until it is started again.
    fn ends(&mut self) -> u64 {
        match self.hears(0, Ended("exit 1")).todo {
            Wait(until) => until.since(self.now).as_secs(),
            other => panic!("it ended, and is to {other:?}"),
        }
    }
}

fn status(next: &ServiceNext) -> Option<ServiceStatus> {
    next.say.as_ref().map(|word| word.status)
}

#[track_caller]
fn says(next: &ServiceNext, status: ServiceStatus, why: &str) {
    let word = next.say.as_ref().expect("it says something");
    assert_eq!(word.status, status, "{word:?}");
    assert!(word.why.as_ref().is_some_and(|said| said.contains(why)), "{word:?} does not say {why:?}");
}

#[test]
fn one_that_ends_is_started_again_after_one_two_four_seconds_and_five_minutes_at_most() {
    let mut service = Service::new(Listened);
    assert_eq!(service.hears(0, Nothing).todo, Start);
    let waits: Vec<u64> = (0..11).map(|_| service.ends()).collect();
    assert_eq!(waits, [1, 2, 4, 8, 16, 32, 64, 128, 256, 300, 300]);
    assert!(matches!(service.hears(299, Nothing).todo, Wait(_)));
    assert_eq!(service.hears(1, Nothing).todo, Start);
    assert_eq!(service_restart_delay(u32::MAX).as_secs(), 300);
}

#[test]
fn one_that_has_listened_for_ten_minutes_begins_at_one_second_again() {
    let mut service = Service::new(Listened);
    assert_eq!([service.ends(), service.ends(), service.ends()], [1, 2, 4]);
    service.hears(4, Listens);
    service.hears(10 * MINUTE - 1, Listens);
    assert_eq!(service.ends(), 8, "a second short of ten minutes");
    service.hears(8, Listens);
    service.hears(10 * MINUTE, Nothing);
    assert_eq!(service.ends(), 1);
}

#[test]
fn one_look_without_an_answer_does_not_begin_the_ten_healthy_minutes_anew() {
    for missed in 1..10 {
        let mut service = Service::new(Listened);
        assert_eq!([service.ends(), service.ends(), service.ends()], [1, 2, 4]);
        service.hears(4, Listens);
        service.hears(missed * MINUTE, Runs);
        service.hears(MINUTE - 1, Listens);
        let mut short = service.clone();
        short.hears((9 - missed) * MINUTE, Listens);
        assert_eq!(short.ends(), 8, "a second short of ten minutes, silent at minute {missed}");
        service.hears((9 - missed) * MINUTE + 1, Listens);
        assert_eq!(service.ends(), 1, "silent at minute {missed}");
    }
}

#[test]
fn a_silent_minute_or_an_end_begins_the_ten_healthy_minutes_anew() {
    for silent in [true, false] {
        let mut service = Service::new(Listened);
        assert_eq!([service.ends(), service.ends(), service.ends()], [1, 2, 4]);
        service.hears(4, Listens);
        let (gone, wait) = if silent { (MINUTE, 8) } else { (2, 16) };
        service.hears(9 * MINUTE, if silent { Runs } else { Ended("exit 1") });
        service.hears(1, Runs);
        service.hears(gone - 1, Listens);
        let mut healthy = service.clone();
        service.hears(10 * MINUTE - 1, Listens);
        assert_eq!(service.ends(), wait, "a second short of ten minutes from when it was back");
        healthy.hears(10 * MINUTE, Listens);
        assert_eq!(healthy.ends(), 1);
    }
}

#[test]
fn one_that_never_listens_is_starting_for_ten_minutes_from_its_first_start_and_then_given_up() {
    let mut service = Service::new(NeverListened);
    let next = service.hears(0, Nothing);
    assert_eq!(next.todo, Start);
    says(&next, Provisioning, "starting");
    service.hears(5 * MINUTE, Runs);
    says(&service.hears(1, Ended("exit 1")), Provisioning, "it ended once: exit 1");
    says(&service.hears(1, Ended("exit 2")), Provisioning, "it ended 2 times, the last time: exit 2");
    let next = service.hears(10 * MINUTE - 3, Nothing);
    assert_eq!((next.todo, status(&next)), (Start, Some(Provisioning)));
    let next = service.hears(1, Nothing);
    assert_eq!(next.todo, GiveUp);
    says(&next, Failed, "did not listen within 10 minutes");
    says(&next, Failed, "the last time: exit 2");
    assert_eq!(service.hears(60 * MINUTE, Nothing), next, "it is never started again");
}

#[test]
fn one_that_runs_is_left_to_its_ten_minutes_and_then_giving_up_stops_it() {
    let mut service = Service::new(NeverListened);
    service.hears(0, Runs);
    assert_eq!(service.hears(10 * MINUTE - 1, Runs).todo, Leave);
    let next = service.hears(1, Runs);
    assert_eq!(next.todo, GiveUp);
    says(&next, Failed, "it runs, but does not listen");
    // It may listen in the moment before it is stopped.
    assert_eq!(service.hears(0, Listens), next);
}

#[test]
fn one_whose_image_cannot_be_fetched_is_given_up_ten_minutes_after_the_first_try_but_never_during_one() {
    let mut service = Service::new(NeverListened);
    let next = service.hears(0, Fetching);
    assert_eq!(next.todo, Leave);
    says(&next, Provisioning, "fetching its image");
    let next = service.hears(MINUTE, NotFetched("no such digest"));
    assert_eq!(next.todo, Start, "the fetcher says how soon it is tried again");
    says(&next, Provisioning, "no such digest");
    service.hears(8 * MINUTE, Fetching);
    let mut late = service.clone();
    assert_eq!(service.hears(5 * MINUTE, Nothing).todo, Leave, "this try may still bring it");
    let next = service.hears(1, NotFetched("timed out"));
    assert_eq!(next.todo, GiveUp);
    says(&next, Failed, "its image could not be fetched: timed out");

    assert_eq!(late.hears(5 * MINUTE, Fetched).todo, Start);
    late.hears(1, Runs);
    let mut again = late.clone();
    assert_eq!(late.hears(10 * MINUTE - 1, Runs).todo, Leave, "ten minutes from its first start");
    assert_eq!(late.hears(1, Runs).todo, GiveUp);
    again.hears(1, Ended("exit 1"));
    again.hears(1, Fetching);
    assert_eq!(again.hears(10 * MINUTE, Nothing).todo, Leave, "nor during a try after its first start");
    assert_eq!(again.hears(1, Fetched).todo, GiveUp);
}

#[test]
fn one_that_has_listened_is_stopped_at_its_fifth_end_in_ten_minutes_and_still_tried() {
    let mut service = Service::new(NeverListened);
    assert_eq!(service.hears(0, Listens).say, Some(ServiceWord { status: Running, why: None }));
    for _ in 0..4 {
        assert_eq!(service.hears(1, Ended("exit 1")).say, None, "it is back before anybody has to know");
        service.hears(10, Listens);
    }
    let next = service.hears(1, Ended("out of memory"));
    says(&next, Stopped, "it ended 5 times, the last time: out of memory");
    assert!(matches!(next.todo, Wait(_)));
    let next = service.hears(16, Nothing);
    assert_eq!((next.todo, status(&next)), (Start, Some(Stopped)));
    assert_eq!(status(&service.hears(1, Runs)), Some(Stopped));
    assert_eq!(status(&service.hears(1, Listens)), Some(Running));
    assert_eq!(service.hears(1, Runs).say, None, "one look without an answer is no sixth end");
}

#[test]
fn five_ends_that_took_longer_than_ten_minutes_are_not_said() {
    let mut service = Service::new(Listened);
    for _ in 0..8 {
        service.hears(1, Listens);
        assert_eq!(service.hears(149, Ended("exit 1")).say, None);
    }
}

#[test]
fn one_that_has_listened_is_stopped_after_a_silent_minute_and_never_ended_or_given_up_for_it() {
    let mut service = Service::new(NeverListened);
    service.hears(0, Listens);
    service.hears(60 * MINUTE, Runs);
    assert_eq!(service.hears(MINUTE - 1, Runs).say, None);
    let next = service.hears(1, Runs);
    assert_eq!(next.todo, Leave);
    says(&next, Stopped, "it runs, but does not listen");
    let next = service.hears(24 * 60 * MINUTE, Runs);
    assert_eq!((next.todo, status(&next)), (Leave, Some(Stopped)));
    service.hears(1, NotFetched("gone"));
    let next = service.hears(60 * MINUTE, Ended("exit 1"));
    assert!(matches!(next.todo, Wait(_)), "nor when its image is gone");
    assert_eq!(status(&service.hears(1, Listens)), Some(Running));
}

#[test]
fn one_that_cannot_be_started_fails_or_stops_with_the_reason_and_is_left_alone_while_it_runs() {
    let mut never = Service::new(NeverListened);
    let next = never.after(0, Nothing, LOCKED);
    assert_eq!(next.todo, GiveUp);
    says(&next, Failed, "its password no longer opens");
    assert_eq!(never.hears(1, Nothing), next, "failed is final, also once it could be started again");

    let mut listened = Service::new(Listened);
    let next = listened.after(0, Nothing, LOCKED);
    assert_eq!(next.todo, Leave);
    says(&next, Stopped, "its password no longer opens");
    let next = listened.hears(1, Nothing);
    assert_eq!(next.todo, Start);
    says(&next, Stopped, "starting");

    for known in [NeverListened, Listened] {
        let mut runs = Service::new(known);
        runs.hears(0, Runs);
        assert_eq!(runs.after(60 * MINUTE, Runs, LOCKED), ServiceNext { todo: Leave, say: None });
        runs.hears(0, Listens);
        assert_eq!(runs.after(1, Listens, LOCKED), ServiceNext { todo: Leave, say: None });
        says(&runs.after(1, Ended("exit 1"), LOCKED), Stopped, "its password no longer opens");
    }
}

#[test]
fn no_room_starts_nothing_and_gives_nothing_up_and_the_ten_minutes_begin_anew_after_it() {
    let mut never = Service::new(NeverListened);
    never.hears(0, Runs);
    never.hears(1, Ended("no space left"));
    let next = never.after(60 * MINUTE, Nothing, FULL);
    assert_eq!(next.todo, Leave);
    says(&next, Provisioning, "the disk is 97% full");
    let mut runs = never.clone();
    assert_eq!(never.hears(1, Nothing).todo, Start);
    never.hears(1, Runs);
    assert_eq!(never.hears(10 * MINUTE - 1, Runs).todo, Leave);
    assert_eq!(never.hears(1, Runs).todo, GiveUp);

    assert_eq!(runs.after(0, Runs, FULL).todo, Leave, "one that runs is left to run");
    assert_eq!(runs.after(60 * MINUTE, Runs, FULL).todo, Leave);
    assert_eq!(runs.hears(1, Runs).todo, Leave);
    assert_eq!(runs.hears(10 * MINUTE, Runs).todo, GiveUp);

    let mut listened = Service::new(NeverListened);
    listened.hears(0, Listens);
    assert_eq!(listened.after(1, Ended("stopped"), FULL), ServiceNext { todo: Leave, say: None });
    assert_eq!(listened.after(MINUTE - 1, Nothing, FULL).say, None);
    says(&listened.after(1, Nothing, FULL), Stopped, "the disk is 97% full");
}

#[test]
fn an_agent_that_starts_goes_on_from_what_the_one_before_knew_with_new_waits_and_minutes() {
    let mut before = Service::new(NeverListened);
    before.hears(0, Runs);
    assert_eq!(before.upkeep.known(), &NeverListened);
    let mut never = Service::new(before.upkeep.known().clone());
    never.hears(9 * MINUTE, Runs);
    assert_eq!(never.hears(10 * MINUTE - 1, Runs).todo, Leave);

    before.hears(1, Listens);
    assert_eq!([before.ends(), before.ends()], [1, 2]);
    let mut listened = Service::new(before.upkeep.known().clone());
    assert_eq!(listened.hears(MINUTE - 1, Nothing), ServiceNext { todo: Start, say: None });
    assert_eq!(status(&listened.hears(1, Nothing)), Some(Stopped));
    assert_eq!(listened.ends(), 1);

    let failed = never.hears(1, Runs);
    let mut given_up = Service::new(never.upkeep.known().clone());
    assert_eq!(
        given_up.hears(0, Runs),
        failed,
        "one the agent before had no time to stop is stopped, with the same why"
    );
}

#[test]
fn one_the_disk_floor_stopped_says_so_at_once_and_starts_with_no_end_counted() {
    let mut service = Service::new(NeverListened);
    service.hears(0, Listens);
    let stopped = service.after(1, ServiceNews::Stopped, FILLED);
    assert_eq!(stopped.todo, Leave);
    assert_eq!(stopped.say.unwrap().why.unwrap(), "it was filling the disk");
    assert_eq!(status(&service.after(60 * MINUTE, ServiceNews::Stopped, FILLED)), Some(Stopped));
    assert_eq!(service.hears(1, Nothing).todo, Start, "with no wait, as it never ended by itself");
    assert_eq!(service.ends(), 1);

    let mut never = Service::new(NeverListened);
    never.hears(0, Runs);
    says(&never.after(60 * MINUTE, ServiceNews::Stopped, FILLED), Provisioning, "filling the disk");
    assert_eq!(never.hears(1, Nothing).todo, Start, "it is not given up for it");
}

/// Everything that can happen, in every order, `steps` deep. A step is a second, or ten minutes in which only time went by.
fn every_order(before: &Service, said: Option<ServiceStatus>, runs: bool, steps: u32) {
    let news = [Nothing, Fetching, Fetched, NotFetched("no"), Runs, Listens, Ended("exit 1")];
    let looks = news.map(|news| (1, news)).into_iter().chain([(10 * MINUTE, Nothing)]);
    let looks = looks.flat_map(|(seconds, news)| [None, FULL, LOCKED].map(|bar| (seconds, news, bar)));
    // Only with why the floor stopped it, or what goes before that, is it told that it did.
    let stopped = [FILLED, LOCKED].map(|bar| (1, ServiceNews::Stopped, bar));
    for (seconds, news, bar) in looks.chain(stopped) {
        let mut service = before.clone();
        let next = service.after(seconds, news, bar);
        let told = format!("{news:?} and {bar:?} after {before:?}: {next:?}");
        let runs =
            matches!(news, Runs | Listens) || (runs && !matches!(news, Ended(_) | ServiceNews::Stopped));
        let now = status(&next).or(said);
        if let (Some(from), Some(to)) = (said, now) {
            let step = TRANSITIONS.iter().any(|(a, _, b)| (*a, *b) == (from, to));
            assert!(from == to || step, "{from} to {to}: {told}");
        }
        match service.upkeep.known() {
            GivenUp(_) => assert_eq!((next.todo, now), (GiveUp, Some(Failed)), "{told}"),
            _ => assert!(next.todo != GiveUp && now != Some(Failed), "{told}"),
        }
        if *before.upkeep.known() != NeverListened {
            assert_eq!(service.upkeep.known(), before.upkeep.known(), "{told}");
        }
        assert!(next.todo != Start || (!runs && bar.is_none()), "{told}");
        if steps > 1 {
            every_order(&service, now, runs, steps - 1);
        }
    }
}

#[test]
fn every_status_it_says_after_another_is_a_step_of_the_transitions() {
    for known in [NeverListened, Listened, GivenUp("it never listened".to_owned())] {
        let new = Service::new(known);
        every_order(&new, None, false, 4);
        // One end short of being said to have stopped.
        let mut ended = new;
        let mut said = None;
        for _ in 0..4 {
            said = status(&ended.hears(1, Ended("exit 1"))).or(said);
        }
        every_order(&ended, said, false, 3);
    }
}
