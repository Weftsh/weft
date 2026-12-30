//! `moves.feature`'s moves over HTTPS (`specs/tla/MovedCertificates.tla`), between real routers whose certificates come from
//! one test authority that takes a few seconds over each, while visitors keep coming (`visitors.rs`). Time is the
//! scenario's clock: it passes for the authority alone, while an order waits, and in the long waits of a move.

use std::sync::Arc;
use std::time::Duration;

use cucumber::{given, then, when};
use weft_adapter_fakes::TestCa;
use weft_adapter_nameserver::ask_txt;
use weft_control_plane::{AppState, InMemory};
use weft_domain::{EnvTarget, Move, MovePhase};
use weft_ports::Clock as _;

use super::moves::{deploy_shop, named};
use super::pool::{WITHIN, everyone_calls_in, join, time_passes};
use super::projects::{weft, weft_with};
use super::time_that_ran::Limit;
use super::visitors::{a_long_wait, more_come, moving, state};
use crate::world::{TOKEN, Weft};

/// How long the authority takes over each order.
const TAKES: Duration = Duration::from_secs(3);
/// For how long a step watches that an authority that refuses has nobody led to the new server: what is watched, not a
/// limit, so it is as long on any machine.
const WATCHED: Duration = Duration::from_millis(500);
/// What one look counts for of it, at most. A halt takes a second of a `Limit`, which would be all of the half second
/// with nothing watched: here it takes no more than one look does.
const A_LOOK: Duration = Duration::from_millis(100);
/// What passes for an order at one look of a step.
const A_SECOND: Duration = Duration::from_secs(1);

/// How many orders the authority takes its time over now.
fn orders(world: &Weft) -> usize {
    world.authority.as_ref().map_or(0, |authority| authority.under_way())
}

/// A step's wait for what takes orders, as a visitor's first answer over HTTPS does.
///
/// While the authority takes its time over an order, a second passes at each of the step's looks. For nothing else does
/// time pass here, so however slow the machine, no server seems quiet. But the looks take the machine's own time: one
/// limit for all of them ran out with the order going on as it should, and the step said that a server had no certificate
/// (#1993). So the limit is for how long nothing goes on, and only this type has time pass for an order: a step cannot
/// have the one without the other.
#[derive(Debug)]
pub(super) struct Waits {
    within: Duration,
    /// Begun when what is waited for last went on.
    limit: Limit,
    /// The scenario's time that orders took since the move, where one is waited for, last went on.
    on_orders: Duration,
    /// Where that move was at the last look.
    seen: Option<Move>,
}

impl Waits {
    /// Until nothing has gone on `within` that long.
    pub(super) fn while_it_goes_on(within: Duration) -> Self {
        Self { within, limit: Limit::of(within), on_orders: Duration::ZERO, seen: None }
    }

    /// The move is at `now`: elsewhere than at the last look, and it went on.
    fn sees(&mut self, now: &Move) {
        if self.seen.as_ref() != Some(now) {
            *self = Self { seen: Some(now.clone()), ..Self::while_it_goes_on(self.within) };
        }
    }

    /// Whether nothing went on for too long. Ask before a look: one is then taken after the limit, however long the
    /// step was held up.
    pub(super) fn are_over(&self) -> bool {
        self.limit.is_over()
    }

    /// A second passes for an order, if one is under way: it goes on. Not without end: a router that orders again and
    /// again gets as long of the scenario's time as nothing may go on for.
    pub(super) fn an_order_takes_its_time(&mut self, world: &Weft) {
        if orders(world) == 0 {
            return;
        }
        world.clock.as_ref().expect("the control plane is not running").advance(A_SECOND);
        if self.on_orders < self.within {
            self.on_orders += A_SECOND;
            self.limit = Limit::of(self.within);
        }
    }
}

/// Looks `every` so often until `look` finds nothing wrong, and has the authority get its time meanwhile.
pub(super) async fn comes_right(world: &Weft, every: Duration, look: impl AsyncFn() -> Result<(), String>) {
    let mut waits = Waits::while_it_goes_on(WITHIN);
    loop {
        let over = waits.are_over();
        let Err(why) = look().await else { return };
        assert!(!over, "{why}; for {WITHIN:?} nothing went on, with {} order(s) under way", orders(world));
        waits.an_order_takes_its_time(world);
        tokio::time::sleep(every).await;
    }
}

/// Every server the scenario connects from now on, and visitors trust the authority as they trust a public one.
#[given("servers serve HTTPS, with certificates from an authority that takes 3 seconds over each")]
fn servers_serve_https(world: &mut Weft) {
    let clock = Arc::clone(world.clock.as_ref().expect("the control plane is not running"));
    let wait = move || {
        let clock = Arc::clone(&clock);
        async move {
            let ready = clock.now().plus(TAKES);
            while clock.now() < ready {
                tokio::time::sleep(Duration::from_millis(5)).await;
            }
        }
    };
    let mut authority = TestCa::new().unwrap().taking_its_time(wait);
    if let Some(at) = world.dns.as_ref().map(super::names::Answering::address) {
        authority = authority
            .resolving(move |name: String| async move { ask_txt(at, &name).await.unwrap_or_default() });
    }
    world.authority = Some(Arc::new(authority));
    // Theirs end in `.test`, which no public authority issues for (decision 0101).
    world.any_name = true;
}

/// The first server of the scenario's: every connection between routers on the loopback comes from 127.0.0.1, which is
/// so the address the others know the holder by. DigitalOcean's, as an agent here cannot add an address to its server,
/// which other clouds need. With less room than the servers that join, so an app is placed on those.
#[given("a server Weft made holds the edge address")]
async fn a_made_server_holds_the_address(world: &mut Weft) {
    let connect = "weft clouds connect digitalocean --region ams3 --max-servers 2";
    let token = weft_contracts::token_variable("digitalocean").expect("a cloud Weft creates servers in");
    let outcome = weft_with(world, connect, TOKEN, &[(token, "provider-token")]).await;
    assert_eq!(outcome.code, 0, "{outcome:?}");
    let create = "weft servers create digitalocean";
    let outcome = weft(world, create, TOKEN).await;
    assert_eq!(outcome.code, 0, "{outcome:?}");
    world.history.push((create.to_owned(), outcome));
    let id = super::clouds::created(world);
    join(world, &id, 512).await;
    let outcome = weft(world, "weft edge enable --cloud digitalocean", TOKEN).await;
    assert!(outcome.code == 0 && outcome.stdout.contains(&format!("held by {id}")), "{outcome:?}");
}

#[given("the server that holds the edge address runs shop's production")]
async fn the_holder_runs_shop(world: &mut Weft) {
    let id = super::clouds::created(world);
    deploy_shop(world, &id).await;
}

/// One look at the move: `None` once it is over. Visitors come between any two looks, so some come in each phase that
/// waits for an order, and the authority has its time.
async fn goes_on(world: &Weft, state: &AppState<InMemory>, waits: &mut Waits) -> Option<Move> {
    more_come(world, 2).await;
    waits.an_order_takes_its_time(world);
    weft_control_plane::moving::step_every_team(state).await;
    let now = moving(state).await?;
    waits.sees(&now);
    Some(now)
}

async fn book(world: &mut Weft, app: &str, from: &str, to: &str) {
    let environment = if app == "production" { EnvTarget::Production } else { EnvTarget::Preview };
    more_come(world, 10).await;
    super::shared_moves::book(world, environment, &named(world, from), &named(world, to)).await;
}

/// The whole move, to where the server it left forgets the app, and visitors after it.
#[when(
    regex = r"^shop's (production|previews) moves? from (srv_\d+|the server that holds the edge address) to (srv_\d+|the server that holds the edge address)$"
)]
async fn moves_to_the_end(world: &mut Weft, app: String, from: String, to: String) {
    book(world, &app, &from, &to).await;
    to_its_end(world).await;
    more_come(world, 20).await;
}

async fn to_its_end(world: &Weft) {
    let state = state(world);
    let mut waits = Waits::while_it_goes_on(2 * WITHIN);
    let (mut idle, mut holds) = (0, 0);
    while let Some(now) = goes_on(world, &state, &mut waits).await {
        assert!(!waits.are_over(), "the move does not go on: {now:?}");
        let is_idle = now.phase == MovePhase::Started && now.led_at.is_none() && orders(world) == 0;
        idle = if is_idle { idle + 1 } else { 0 };
        // The authority is done, and what is waited for is the new server's word, which goes with its next call: a held
        // one has run out by the clock. Twice at most, which is less than the minute after which the old server's
        // silence on its certificates would count.
        if idle == 5 && holds < 2 {
            (idle, holds) = (0, holds + 1);
            let clock = world.clock.as_ref().expect("the control plane is not running");
            clock.advance(Duration::from_secs(weft_contracts::MAX_HOLD_SECONDS));
            everyone_calls_in(world).await;
        }
        if now.led_at.is_some() && now.names_at.is_some() {
            // The server it left forwards for ten minutes more.
            a_long_wait(world, Duration::from_secs(11 * 60)).await;
        }
    }
}

/// From now on, every order is refused: of the scenario's servers, only one an app moves to has any to make.
#[given("the authority gives no more certificates")]
fn gives_no_more(world: &mut Weft) {
    world.authority.as_ref().expect("the servers serve no HTTPS").find_nobody(true);
}

#[when(
    regex = r"^shop's production moves from (srv_\d+) to the server that holds the edge address, and 23 hours pass$"
)]
async fn moves_for_23_hours(world: &mut Weft, from: String) {
    book(world, "production", &from, "the server that holds the edge address").await;
    let state = state(world);
    let mut waits = Waits::while_it_goes_on(WITHIN);
    while goes_on(world, &state, &mut waits).await.expect("the move is over").phase != MovePhase::Started {
        assert!(!waits.are_over(), "the new server does not run shop");
    }
    a_long_wait(world, Duration::from_secs(23 * 60 * 60)).await;
    // Asked again after so long, the authority refuses again.
    watch(async || {
        let shop = goes_on(world, &state, &mut waits).await.expect("the move is over");
        assert!(shop.led_at.is_none(), "visitors are led to a server with no certificate: {shop:?}");
    })
    .await;
}

/// Takes `look` again and again for `WATCHED` of time that ran.
async fn watch(mut look: impl AsyncFnMut()) {
    let mut watched = Duration::ZERO;
    while watched < WATCHED {
        let one = Limit::of(A_LOOK);
        look().await;
        watched += one.ran().min(A_LOOK);
    }
}

#[when("the day since the move began is over")]
async fn the_day_is_over(world: &mut Weft) {
    let state = state(world);
    time_passes(world, Duration::from_secs(60 * 60)).await;
    weft_control_plane::moving::step_every_team(&state).await;
    let led = moving(&state).await.expect("the move ended before visitors were led to the new server");
    assert!(led.led_at.is_some(), "{led:?}");
    for _ in 0..2 {
        time_passes(world, Duration::from_secs(11 * 60)).await;
        weft_control_plane::moving::step_every_team(&state).await;
    }
}

#[then("shop's move is over")]
async fn the_move_is_over(world: &mut Weft) {
    let left = moving(&state(world)).await;
    assert!(left.is_none(), "{left:?}");
}

#[then(
    regex = r"^`weft activity` says the server that holds the edge address has no certificate for (\S+), and why$"
)]
async fn activity_names_it(world: &mut Weft, name: String) {
    let (id, host) = (super::clouds::created(world), super::hosts::scoped_host(world, &name).await);
    let said = weft(world, "weft activity", TOKEN).await.stdout;
    let line = said.lines().find(|line| line.contains(&format!("go to {id}, which has no certificate for")));
    let line = line.unwrap_or_else(|| panic!("{said}"));
    assert!(line.contains(&host) && said.contains("was not answered"), "{said}");
}

#[then(regex = r"^the authority was asked for no certificate of (\S+)'s own$")]
async fn no_certificate_of_its_own(world: &mut Weft, name: String) {
    let host = super::hosts::scoped_host(world, &name).await;
    let issued = world.authority.as_ref().expect("the servers serve no HTTPS").issued();
    assert!(issued.iter().any(|name| name == "*.preview.test") && !issued.contains(&host), "{issued:?}");
}

#[cfg(test)]
#[path = "moves_https_tests.rs"]
mod tests;
