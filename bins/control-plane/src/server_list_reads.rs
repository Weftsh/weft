//! Reading all that `servers.list` shows of a team (decision 0265): in Postgres in one statement, and one more for its
//! cloud accounts, in memory store by store.

use weft_adapter_postgres::ServerList;
use weft_domain::{CloudServer, ProjectId, ServerId, ShownConnection, TeamId, Timestamp};
use weft_ports::{
    AppStateStore, DomainStore, HygieneStore, MoveStore, ProjectStore, ServerStore, SpreadStore,
};

use crate::state::AppState;
use crate::stores::{InMemory, Postgres};

pub trait ReadServerList: Sized {
    /// What `team`'s list of servers is made of, with what servers said of their apps since `words_since`, and of
    /// themselves since `hygiene_since`.
    fn server_list(
        state: &AppState<Self>,
        team: &TeamId,
        words_since: Timestamp,
        hygiene_since: Timestamp,
    ) -> impl Future<Output = Result<ServerList, String>> + Send
    where
        Self: crate::stores::Stores;

    /// The servers Weft made in `team`'s cloud accounts. The list is shown without them where they cannot be read.
    fn made_in_clouds(
        state: &AppState<Self>,
        team: &TeamId,
    ) -> impl Future<Output = Result<Vec<CloudServer>, String>> + Send
    where
        Self: crate::stores::Stores;
}

fn said(error: impl std::fmt::Display) -> String {
    error.to_string()
}

impl ReadServerList for Postgres {
    async fn server_list(
        state: &AppState<Self>,
        team: &TeamId,
        words_since: Timestamp,
        hygiene_since: Timestamp,
    ) -> Result<ServerList, String> {
        state.servers.server_list(team, words_since, hygiene_since).await.map_err(said)
    }

    async fn made_in_clouds(state: &AppState<Self>, team: &TeamId) -> Result<Vec<CloudServer>, String> {
        state.clouds.made_in_clouds(team).await.map_err(said)
    }
}

impl ReadServerList for InMemory {
    async fn server_list(
        state: &AppState<Self>,
        team: &TeamId,
        words_since: Timestamp,
        hygiene_since: Timestamp,
    ) -> Result<ServerList, String> {
        let servers = state.servers.list(team).await.map_err(said)?;
        let projects = state.projects.list(team).await.map_err(said)?;
        let (from, ids): (Vec<ServerId>, Vec<ProjectId>) =
            (servers.iter().map(|s| s.id.clone()).collect(), projects.iter().map(|p| p.id.clone()).collect());
        let connections = state.servers.connections(team).await.map_err(said)?;
        Ok(ServerList {
            // Before the placements: a spread that becomes the home between the two is read as both, never as neither.
            spreads: state.servers.spreads_of(&ids).await.map_err(said)?,
            placements: state.servers.placements_of(&ids).await.map_err(said)?,
            domains: state.custom_domains.of_projects(&ids).await.map_err(said)?,
            last_off: state.servers.last_off(&from, &ids).await.map_err(said)?,
            moving: state.servers.moving_in(team).await.map_err(said)?,
            connections: connections.into_iter().map(ShownConnection::from).collect(),
            words: state.app_states.read(team, words_since).await.map_err(said)?,
            hygiene: state.hygiene.read(team, hygiene_since).await.map_err(said)?,
            sending: state.servers.sending_lines(team).await.map_err(said)?,
            servers,
            projects,
        })
    }

    async fn made_in_clouds(state: &AppState<Self>, team: &TeamId) -> Result<Vec<CloudServer>, String> {
        let accounts = state.clouds(team).accounts().await.map_err(said)?;
        Ok(accounts.into_iter().flat_map(|(_, made)| made).collect())
    }
}
