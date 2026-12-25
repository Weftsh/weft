//! What a booked move leaves a person to do by hand (decision 0071): point each custom domain that reaches the
//! production by an address at the server it moves to, which only the domain's owner can. Said in the activity log
//! for every app a drain books, not only the first, whose move the drain's own answer describes.

use core::net::IpAddr;

use weft_domain::{CustomDomain, EnvTarget, Move, ServerId, points_by_address};
use weft_ports::{ActivityStore, Clock, DomainStore, Ids, MoveStore, ProjectStore, ServerStore, SpreadStore};

use crate::less_memory::less_memory;
use crate::moving::{MoveError, Moving};

impl<S, P, A, D, I, C> Moving<'_, S, P, A, D, I, C>
where
    S: ServerStore + MoveStore + SpreadStore + ?Sized,
    P: ProjectStore + ?Sized,
    A: ActivityStore + ?Sized,
    D: DomainStore + ?Sized,
    I: Ids + ?Sized,
    C: Clock + ?Sized,
{
    /// Why `booked` was booked, for the activity log: the server it leaves drains, then, for a production, each
    /// custom domain to point at the server it moves to, then that it has less memory there than the `had` it had.
    pub(crate) async fn why_booked(&self, booked: &Move, had: u64) -> Result<String, MoveError> {
        let mut why = vec![format!("{} is draining", booked.from)];
        if booked.environment == EnvTarget::Production {
            let domains = self.domains.list(&booked.project).await?;
            let by_address: Vec<CustomDomain> =
                domains.into_iter().filter(|domain| points_by_address(domain, self.published)).collect();
            if !by_address.is_empty() {
                let records = self.servers.list(self.team).await?;
                let address = records.iter().find(|record| record.id == booked.to).and_then(|r| r.address);
                why.extend(by_address.iter().map(|domain| repoint(domain, &booked.to, address)));
            }
        }
        if booked.memory_mb < had {
            let records = self.servers.list(self.team).await?;
            let there = records.iter().find(|record| record.id == booked.to);
            why.extend(there.and_then(|there| less_memory(had, booked.memory_mb, there)));
        }
        Ok(why.join("; "))
    }
}

/// The record `domain` needs once production runs on `to`, in words.
pub(crate) fn repoint(domain: &CustomDomain, to: &ServerId, address: Option<IpAddr>) -> String {
    match address {
        Some(IpAddr::V4(address)) => format!("point {domain}'s A record at {to}'s address, {address}"),
        Some(IpAddr::V6(address)) => format!("point {domain}'s AAAA record at {to}'s address, {address}"),
        None => format!("point {domain}'s A record at {to}'s address, which its agent has not said yet"),
    }
}
