//! A moving app's routes in a server's routing table (decision 0071): each says the asking server's part in the
//! move, by its phase, so its agent and router act on it.

use std::collections::BTreeMap;

use weft_contracts::RouteMove;
use weft_domain::{EnvTarget, MovePart, ProjectId, ServerId, TeamId};
use weft_ports::{MoveStore, ServerStore};

use super::agent::unavailable;
use super::failure::Failure;
use crate::state::{AppState, Stores};

/// The asking server's part in each of its team's apps that moves through it now.
#[derive(Debug, Default)]
pub(super) struct Parts(BTreeMap<(ProjectId, EnvTarget), RouteMove>);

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
        let mut parts = BTreeMap::new();
        for moving in mine {
            let id = moving.id.to_string();
            let part = match moving.part_of(asking) {
                None => continue,
                Some(MovePart::Arriving) => RouteMove::Arriving { id },
                Some(MovePart::Leaving) => RouteMove::Leaving { id },
                Some(MovePart::Arrived) => RouteMove::Arrived { id },
                Some(MovePart::Forwarding) => {
                    let Some(to) = records.iter().find(|r| r.id == moving.to).and_then(|r| r.address) else {
                        continue;
                    };
                    RouteMove::Forwarding { id, to }
                }
            };
            parts.insert((moving.project, moving.environment), part);
        }
        Ok(Self(parts))
    }

    /// The asking server's part in moving the app `project`'s `environment`, if it moves through it.
    pub(super) fn part(&self, project: &ProjectId, environment: EnvTarget) -> Option<&RouteMove> {
        self.0.get(&(project.clone(), environment))
    }
}
