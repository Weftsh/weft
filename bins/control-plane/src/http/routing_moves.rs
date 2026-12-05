//! A moving app's routes in a server's routing table (decision 0071): each says the asking server's part in the
//! move, by its phase, so its agent and router act on it.

use std::collections::BTreeMap;
use std::net::IpAddr;

use weft_contracts::RouteMove;
use weft_domain::{EnvTarget, MovePart, ProjectId, ServerId, TeamId};
use weft_ports::{MoveStore, ServerStore};

use super::agent::unavailable;
use super::failure::Failure;
use crate::state::{AppState, Stores};

/// The asking server's part in each of its team's apps that moves through it now, and the servers forwarding to it.
#[derive(Debug, Default)]
pub(super) struct Parts {
    parts: BTreeMap<(ProjectId, EnvTarget), RouteMove>,
    /// The addresses of the servers that forward to the asking one, each through a move's forwarding window.
    pub(super) forwarders: Vec<IpAddr>,
}

impl Parts {
    /// What `asking` does in each move of `team`'s that touches it; nothing for a table no server asks for. A
    /// server forwards to the target's address, so a target that never said where it is is forwarded to by none.
    pub(super) async fn of<S: Stores>(
        state: &AppState<S>,
        team: &TeamId,
        asking: Option<&ServerId>,
    ) -> Result<Self, Failure> {
        let Some(asking) = asking else { return Ok(Self::default()) };
        let moving = state.servers.moving().await.map_err(unavailable)?;
        let mine: Vec<_> = moving.into_iter().filter(|m| &m.team == team && m.touches(asking)).collect();
        if mine.is_empty() {
            return Ok(Self::default());
        }
        let records = state.servers.list(team).await.map_err(unavailable)?;
        let address = |server: &ServerId| records.iter().find(|r| &r.id == server).and_then(|r| r.address);
        let mut parts = BTreeMap::new();
        let mut forwarders = Vec::new();
        for moving in mine {
            if moving.forwards_to(asking)
                && let Some(from) = address(&moving.from)
            {
                forwarders.push(from);
            }
            let id = moving.id.to_string();
            let part = match moving.part_of(asking) {
                None => continue,
                Some(MovePart::Arriving) => RouteMove::Arriving { id },
                Some(MovePart::Leaving) => RouteMove::Leaving { id },
                Some(MovePart::Arrived) => RouteMove::Arrived { id },
                Some(MovePart::Forwarding) => {
                    let Some(to) = address(&moving.to) else { continue };
                    RouteMove::Forwarding { id, to }
                }
            };
            parts.insert((moving.project, moving.environment), part);
        }
        forwarders.sort();
        forwarders.dedup();
        Ok(Self { parts, forwarders })
    }

    /// The asking server's part in moving the app `project`'s `environment`, if it moves through it.
    pub(super) fn part(&self, project: &ProjectId, environment: EnvTarget) -> Option<&RouteMove> {
        self.parts.get(&(project.clone(), environment))
    }
}
