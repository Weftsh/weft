//! What a booked move leaves a person to do by hand (decision 0071): point each custom domain that reaches the
//! production by an address at the server it moves to, which only the domain's owner can. Said in the activity log
//! for every app a drain books, not only the first, whose move the drain's own answer describes.

use core::net::IpAddr;

use weft_domain::{CustomDomain, EnvTarget, Move, ServerId, SpreadPhase, points_by_address};
use weft_ports::{ActivityStore, Clock, DomainStore, Ids, ProjectStore, TellsOfThePool};

use crate::cloud_errors::listed;
use crate::moving::{MoveError, Moving};

impl<S, P, A, D, I, C> Moving<'_, S, P, A, D, I, C>
where
    S: TellsOfThePool<A> + ?Sized,
    P: ProjectStore + ?Sized,
    A: ActivityStore + ?Sized,
    D: DomainStore + ?Sized,
    I: Ids + ?Sized,
    C: Clock + ?Sized,
{
    /// Why `booked` was booked, for the activity log: the server it leaves drains, then, for a production, each
    /// custom domain to point at the server it moves to.
    pub(crate) async fn why_booked(&self, booked: &Move) -> Result<String, MoveError> {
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
        Ok(why.join("; "))
    }

    /// The apps `server` serves a spread of for another of the team's servers (decision 0178), by name: a drain has each
    /// leave it. One still starting served nobody, and is stopped at once.
    pub(crate) async fn served_for_others(&self, server: &ServerId) -> Result<Vec<String>, MoveError> {
        let mut spreads = self.servers.spreads().await?;
        spreads.retain(|s| {
            &s.server == server && matches!(s.phase, SpreadPhase::Serving | SpreadPhase::Leaving)
        });
        if spreads.is_empty() {
            return Ok(Vec::new());
        }
        let projects = self.projects.list(self.team).await?;
        let served = projects.iter().filter(|project| spreads.iter().any(|s| s.project == project.id));
        Ok(served.map(|project| project.name.to_string()).collect())
    }
}

/// A drain that moved no app yet, for the activity log: what was done, and what is still to go.
pub(crate) fn drained_in_words(server: &ServerId, apps: usize, leaving: &[String]) -> (String, String) {
    match (apps, leaving) {
        (0, []) => (format!("drained {server}, which runs no apps"), String::new()),
        (0, _) => (format!("draining {server}"), and_leaving("it runs no app of its own", leaving)),
        _ => {
            (format!("draining {server}"), and_leaving("its apps move to the team's other servers", leaving))
        }
    }
}

/// `why`, and that the server drained goes on serving `leaving` for a while, if anything.
pub(crate) fn and_leaving(why: &str, leaving: &[String]) -> String {
    if leaving.is_empty() {
        return why.to_owned();
    }
    let apps = listed(leaving);
    format!(
        "{why}; it goes on serving {apps} for about ten minutes, as visitors move to the other servers that do"
    )
}

/// The record `domain` needs once production runs on `to`, in words.
pub(crate) fn repoint(domain: &CustomDomain, to: &ServerId, address: Option<IpAddr>) -> String {
    match address {
        Some(IpAddr::V4(address)) => format!("point {domain}'s A record at {to}'s address, {address}"),
        Some(IpAddr::V6(address)) => format!("point {domain}'s AAAA record at {to}'s address, {address}"),
        None => format!("point {domain}'s A record at {to}'s address, which its agent has not said yet"),
    }
}
