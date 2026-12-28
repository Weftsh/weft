//! What a provider can do to a caller, which a test has [`FakeCloud`] do.

use std::collections::BTreeMap;
use std::task::{Poll, Waker};

use weft_ports::ProviderError;

use super::{FakeCloud, lock};

/// What the fake does wrong, until it has done it or a test says otherwise.
#[derive(Debug, Default)]
pub(super) struct Faults {
    /// How many lists from now on leave out the server of this name.
    left_out: Option<(String, u32)>,
    /// The address asked for without end.
    unanswered: Option<String>,
    /// Whether anyone has asked for it, and waits.
    kept_waiting: bool,
    /// Who waits for its answer.
    waiting: Vec<Waker>,
    /// The token that opens the account in place of the one it was made with.
    renewed: Option<String>,
    /// The servers it will not destroy, by name, and what it says.
    kept: BTreeMap<String, ProviderError>,
    /// What it says when it is asked where an address is.
    asking: Option<ProviderError>,
    /// What it says when it is asked to route an address.
    routing: Option<ProviderError>,
    /// The next address is moved, and the answer saying so lost.
    lose_move: bool,
    /// It takes its time over every move it is asked for.
    slow_moves: bool,
    /// Each address on its way, and to which server, by the provider's ids.
    moving: BTreeMap<String, String>,
    /// The next address is made, and the answer saying so lost.
    lose_address: bool,
    /// What it says when it is asked to take an address back.
    keeping: Option<ProviderError>,
    /// It keeps no name an address is given, as DigitalOcean does not.
    unnamed: bool,
    /// Whoever asks for its list, or for a server to be destroyed, waits.
    silent: bool,
    /// How many have waited for that.
    held_up: usize,
}

impl FakeCloud {
    /// Its servers are numbered after `made` others: a provider gives no two servers of all its accounts one id.
    #[must_use]
    pub fn numbered_after(self, made: u64) -> Self {
        *lock(&self.made) = made;
        self
    }

    /// The account's token ran out: `token` opens it from now on, and no other.
    pub fn renew_token(&self, token: &str) {
        lock(&self.faults).renewed = Some(token.to_owned());
    }

    pub(crate) fn check(&self, token: &str) -> Result<(), ProviderError> {
        let opens = lock(&self.faults).renewed.as_deref().unwrap_or(&self.token) == token;
        if opens { Ok(()) } else { Err(ProviderError::Refused("unauthorized".to_owned())) }
    }

    /// It says `error` whenever it is asked to destroy the server named `name`, and does not.
    pub fn refuse_to_destroy(&self, name: &str, error: ProviderError) {
        lock(&self.faults).kept.insert(name.to_owned(), error);
    }

    /// It destroys the server named `name` when it is asked to.
    pub fn destroys_again(&self, name: &str) {
        lock(&self.faults).kept.remove(name);
    }

    /// Whether the server named `name` may be destroyed.
    pub(super) fn lets_go_of(&self, name: &str) -> Result<(), ProviderError> {
        lock(&self.faults).kept.get(name).cloned().map_or(Ok(()), Err)
    }

    /// It says `error` whenever it is asked where an address is; `None`, and it says where again.
    pub fn fail_asking(&self, error: Option<ProviderError>) {
        lock(&self.faults).asking = error;
    }

    pub(super) fn says_where(&self) -> Result<(), ProviderError> {
        lock(&self.faults).asking.clone().map_or(Ok(()), Err)
    }

    /// It says `error` whenever it is asked to route an address, and does not; `None`, and it routes them again.
    pub fn fail_routing(&self, error: Option<ProviderError>) {
        lock(&self.faults).routing = error;
    }

    pub(super) fn routes(&self) -> Result<(), ProviderError> {
        lock(&self.faults).routing.clone().map_or(Ok(()), Err)
    }

    /// The next address it is asked to route is routed, but the answer saying so is lost.
    pub fn lose_next_move(&self) {
        lock(&self.faults).lose_move = true;
    }

    pub(super) fn answers_for_a_move(&self) -> Result<(), ProviderError> {
        let lost = std::mem::take(&mut lock(&self.faults).lose_move);
        if lost { Err(ProviderError::Unavailable("the request timed out".to_owned())) } else { Ok(()) }
    }

    /// It says yes to every move from now on, as DigitalOcean and Hetzner do, before it has made it, and refuses another
    /// of the same address until that one is over (`end_move`).
    pub fn take_time_to_move(&self) {
        lock(&self.faults).slow_moves = true;
    }

    /// Whether it only begins to route the address `id` to `machine`.
    pub(super) fn begins_to_move(&self, id: &str, machine: &str) -> Result<bool, ProviderError> {
        let mut faults = lock(&self.faults);
        if faults.moving.contains_key(id) {
            return Err(ProviderError::Rejected("the address is locked".to_owned()));
        }
        if faults.slow_moves {
            faults.moving.insert(id.to_owned(), machine.to_owned());
        }
        Ok(faults.slow_moves)
    }

    /// Every move it said yes to is over: each address is routed to its new server if they `succeeded`.
    pub fn end_move(&self, succeeded: bool) {
        let moving = std::mem::take(&mut lock(&self.faults).moving);
        for (id, machine) in moving.into_iter().filter(|_| succeeded) {
            if let Some((address, _)) = lock(&self.addresses).kept.get_mut(&id) {
                address.routed_to = Some(machine);
            }
        }
    }

    /// The next address is made, but the answer saying so is lost, as when the call times out after the provider has acted.
    pub fn lose_next_address(&self) {
        lock(&self.faults).lose_address = true;
    }

    pub(super) fn answers_for_an_address(&self) -> Result<(), ProviderError> {
        let lost = std::mem::take(&mut lock(&self.faults).lose_address);
        if lost { Err(ProviderError::Unavailable("the request timed out".to_owned())) } else { Ok(()) }
    }

    /// It says `error` whenever it is asked to take an address back, and goes on billing it; `None`, and it takes them.
    pub fn keep_addresses(&self, error: Option<ProviderError>) {
        lock(&self.faults).keeping = error;
    }

    pub(super) fn takes_back_addresses(&self) -> Result<(), ProviderError> {
        lock(&self.faults).keeping.clone().map_or(Ok(()), Err)
    }

    /// It keeps no name an address is given from now on.
    pub fn name_no_addresses(&self) {
        lock(&self.faults).unnamed = true;
    }

    pub(super) fn names_addresses(&self) -> bool {
        !lock(&self.faults).unnamed
    }

    /// The next `lists` lists leave out the server named `name`, as one read a page at a time can when another server
    /// is removed between two of its pages.
    pub fn leave_out_of_lists(&self, name: &str, lists: u32) {
        lock(&self.faults).left_out = Some((name.to_owned(), lists));
    }

    /// Asking for the address `id` is never answered from now on, as by a provider that takes a connection and hangs.
    pub fn never_answer_for(&self, id: &str) {
        lock(&self.faults).unanswered = Some(id.to_owned());
    }

    /// Whoever asks for its list, or for a server to be destroyed, waits from now on, until `answer_after_all`.
    pub fn answer_nobody(&self) {
        lock(&self.faults).silent = true;
    }

    /// How many have waited since `answer_nobody`.
    pub fn held_up(&self) -> usize {
        lock(&self.faults).held_up
    }

    /// Once it answers those who ask for its list, or for a server to be destroyed.
    pub(super) async fn answers(&self) {
        let mut counted = false;
        std::future::poll_fn(|asks| {
            let mut faults = lock(&self.faults);
            if !faults.silent {
                return Poll::Ready(());
            }
            faults.held_up += usize::from(!std::mem::replace(&mut counted, true));
            faults.waiting.push(asks.waker().clone());
            Poll::Pending
        })
        .await;
    }

    /// Whoever waits is answered after all: for an address, with where it was when they asked.
    pub fn answer_after_all(&self) {
        let mut faults = lock(&self.faults);
        (faults.unanswered, faults.silent) = (None, false);
        faults.waiting.drain(..).for_each(Waker::wake);
    }

    /// Whether anyone has asked for the address that is never answered for.
    pub fn keeps_someone_waiting(&self) -> bool {
        lock(&self.faults).kept_waiting
    }

    /// Once asking for `id` is answered.
    pub(super) async fn answers_for(&self, id: &str) {
        std::future::poll_fn(|asks| {
            let mut faults = lock(&self.faults);
            if faults.unanswered.as_deref() != Some(id) {
                return Poll::Ready(());
            }
            faults.kept_waiting = true;
            faults.waiting.push(asks.waker().clone());
            Poll::Pending
        })
        .await;
    }

    /// The server the list asked for now leaves out, if it leaves one out.
    pub(super) fn left_out(&self) -> Option<String> {
        let mut faults = lock(&self.faults);
        let (name, lists) = faults.left_out.take()?;
        if lists > 1 {
            faults.left_out = Some((name.clone(), lists - 1));
        }
        (lists > 0).then_some(name)
    }
}
