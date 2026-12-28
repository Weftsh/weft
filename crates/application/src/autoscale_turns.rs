//! A look's turn at the database (decision 1288): many teams are looked at side by side, and only so many of the looks may
//! ask it at once. The wait can be long, so it is over before a look sees how old its rows are, and before the time is
//! noted of those it reads again: none is older than it says, and none is acted on that grew old in the wait.

use std::fmt::Debug;
use std::future::Future;
use std::pin::Pin;

/// Until it has come.
pub type Comes<'a> = Pin<Box<dyn Future<Output = ()> + Send + 'a>>;

pub trait Turns: Debug + Send + Sync {
    /// Waits for the look's turn, unless it has it: what it asks the stores next, it asks at once. It has it until it
    /// waits for something else, as a cloud.
    fn comes(&self) -> Comes<'_>;
}

/// Where nobody has to wait.
#[derive(Debug)]
pub struct AnyTime;

impl Turns for AnyTime {
    fn comes(&self) -> Comes<'_> {
        Box::pin(std::future::ready(()))
    }
}
