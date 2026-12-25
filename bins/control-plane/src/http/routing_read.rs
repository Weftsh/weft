//! All that a team's routing tables are made of, read once for as many of its servers as are asked about: each server's
//! table is then built from it with no store (`routing_table::table_of`). Everything in it is the team's own (decision
//! 0041), and read in as many reads however many projects the team has and however many servers ask (decision 0162).

use std::sync::atomic::Ordering;

use weft_application::{CloudError, Lingering, lingering_by, pinned_among};
use weft_contracts::{BypassDigest, PreviewSignIn};
use weft_domain::network::Network;
use weft_domain::{
    AppSay, CloudServer, CustomDomain, EdgeRecord, Move, OurDomains, Placement, Project, ProjectId,
    ServerApps, ServerId, ServerRecord, Spread, TeamId,
};
use weft_ports::{
    AppStateStore, BypassStore, CloudStore, DeploymentStore, DomainStore, EdgeStore, FigureStore, MoveStore,
    NetworkStore, Routed, ServerStore, SpreadStore,
};

use super::agent::unavailable;
use super::failure::Failure;
use super::routing_published::{Published, published};
use super::routing_table::routed_projects;
use crate::state::{AppState, Stores};

/// What is known of one team at one time, for the tables of all its servers.
#[derive(Debug, Default)]
pub(super) struct TeamReading {
    /// The team's projects that have routes, and what each routes, in the same order.
    pub(super) projects: Vec<Project>,
    pub(super) routed: Vec<Routed>,
    /// The deploys that have the say over the memory of its projects' apps.
    pub(super) says: Vec<AppSay>,
    /// The spreads of its projects that are not private.
    pub(super) spreads: Vec<Spread>,
    pub(super) placements: Vec<Placement>,
    pub(super) domains: Vec<(CustomDomain, ProjectId)>,
    /// Its moves that are not over.
    pub(super) moving: Vec<Move>,
    pub(super) servers: Vec<ServerRecord>,
    /// The productions whose domains a server they moved off forwards still.
    pub(super) lingering: Vec<Lingering>,
    /// Its edge, with the servers Weft made for the team.
    pub(super) edge: Option<(EdgeRecord, Vec<CloudServer>)>,
    /// What its servers said of their apps that is still fresh; none while no production spreads.
    pub(super) words: Vec<ServerApps>,
    /// The share links each project revoked.
    pub(super) revoked: Vec<(ProjectId, String)>,
    pub(super) published: Published,
    pub(super) networks: Vec<Network>,
    /// The bypass tokens of its projects.
    pub(super) bypass: Vec<BypassDigest>,
    /// GitHub sign-in, when it is set up.
    pub(super) sign_in: Option<PreviewSignIn>,
    /// The key this control plane signs grants with, and all it does while its secret key changes.
    pub(super) key: String,
    pub(super) keys: Vec<String>,
    pub(super) wildcard: Option<String>,
    pub(super) freeze_previews_after: Option<u64>,
    pub(super) platform: String,
    pub(super) previews: String,
}

impl TeamReading {
    /// Reads `team`. What only some teams need is read for those alone: the newest moves off its servers where a domain
    /// pins a production, the servers Weft made where it has an edge, and its servers' words where a production spreads.
    pub(super) async fn read<S: Stores>(state: &AppState<S>, team: &TeamId) -> Result<Self, Failure> {
        let (projects, ids) = routed_projects(state, team).await?;
        // Who has the say over an app's memory before what is set aside for it, which it never adds to (`Memory::told`).
        let says = state.servers.says_of(&ids).await.map_err(unavailable)?;
        // The spreads before the placements: a failover that lands between the two makes a spread's server the home, which
        // is then read as both, and never as neither, which would stop the app there (`specs/tla/SpreadTable.tla`). And
        // the moves after both.
        let spreads = team_spreads(state, team, &projects).await?;
        let placements = state.servers.placements_of(&ids).await.map_err(unavailable)?;
        let domains = state.custom_domains.of_projects(&ids).await.map_err(unavailable)?;
        let moving = state.servers.moving_in(team).await.map_err(unavailable)?;
        // The team's servers before its edge: read after it, one that took the address in between and then left the pool
        // would seem to have no part in the edge while the address is routed to it (`weft_domain::edge::with_a_part`,
        // `EdgeAddressToldMC.must-fail-edgefirst`).
        let servers = state.servers.list(team).await.map_err(unavailable)?;
        let edge = match state.servers.edge(team).await.map_err(unavailable)? {
            Some(edge) => Some((edge, state.clouds.servers(team).await.map_err(CloudError::from)?)),
            None => None,
        };
        let lingering = lingering(state, &domains, &placements, &servers).await?;
        let words = if spreads.is_empty() {
            Vec::new()
        } else {
            state.app_states.read(team, super::app_states::since(state.clock.now())).await?
        };
        let revoked = state.share_links().named_revoked(&ids).await.map_err(unavailable)?;
        let routed = state.deployments.routed(&ids).await.map_err(unavailable)?;
        let published = published(state, team).await?;
        let networks = state.networks.of_team(team).await.map_err(unavailable)?;
        let (bypass, sign_in) = openers(state, team, &ids).await?;
        // While the secret key changes, a grant signed under either key is good at every router (decision 0176).
        let keys = state.secret_keys.as_ref().map(|keys| keys.signer.public_keys());
        Ok(Self {
            projects,
            routed,
            says,
            spreads,
            placements,
            domains,
            moving,
            servers,
            lingering,
            edge,
            words,
            revoked,
            published,
            networks,
            bypass,
            sign_in,
            key: state.signer.public_key(),
            keys: keys.filter(|keys| keys.len() > 1).unwrap_or_default(),
            wildcard: state.wildcard().offered_to(team, &state.domains.previews),
            freeze_previews_after: state.freeze_previews_after,
            platform: state.domains.platform.clone(),
            previews: state.domains.previews.clone(),
        })
    }

    /// The domains whose names Weft gives out.
    pub(super) fn ours(&self) -> OurDomains<'_> {
        OurDomains { platform: &self.platform, previews: &self.previews }
    }
}

/// The spreads of those of `team`'s `projects` that are not private. A private project never spreads (decision 0167):
/// were a spread of one left over, it would run nowhere but its home.
async fn team_spreads<S: Stores>(
    state: &AppState<S>,
    team: &TeamId,
    projects: &[Project],
) -> Result<Vec<Spread>, Failure> {
    let open: Vec<_> = projects.iter().filter(|p| !p.access.private).map(|p| p.id.clone()).collect();
    let mut spreads = state.servers.spreads_of(&open).await.map_err(unavailable)?;
    spreads.retain(|spread| &spread.team == team);
    Ok(spreads)
}

/// The productions that `servers` forward still, of those `domains` pin. Most teams pin nothing, and need no read to say
/// so.
pub(super) async fn lingering<S: Stores>(
    state: &AppState<S>,
    domains: &[(CustomDomain, ProjectId)],
    placements: &[Placement],
    servers: &[ServerRecord],
) -> Result<Vec<Lingering>, Failure> {
    let pinned = pinned_among(domains, state.names_published.load(Ordering::Relaxed));
    if pinned.is_empty() {
        return Ok(Vec::new());
    }
    let from: Vec<ServerId> = servers.iter().map(|server| server.id.clone()).collect();
    let ids: Vec<ProjectId> = pinned.keys().cloned().collect();
    let last_off = state.servers.last_off(&from, &ids).await.map_err(unavailable)?;
    Ok(lingering_by(last_off, &pinned, placements, servers))
}

/// Who may open a preview besides the project's policy: the bypass tokens of the team's own projects (`ours`),
/// and GitHub sign-in when it is set up.
async fn openers<S: Stores>(
    state: &AppState<S>,
    team: &TeamId,
    ours: &[ProjectId],
) -> Result<(Vec<BypassDigest>, Option<PreviewSignIn>), Failure> {
    let bypass = state
        .bypass_tokens
        .of_projects(ours)
        .await
        .map_err(unavailable)?
        .into_iter()
        .map(|(project, token)| BypassDigest {
            project: project.to_string(),
            digest: token.digest,
            scope: token.scope.as_str().to_owned(),
        })
        .collect();
    let sign_in = match state.github {
        Some(_) => {
            let members = state.accounts().members(team).await?;
            Some(PreviewSignIn {
                url: state.public_url.clone(),
                key: state.signer.public_key(),
                member_ids: members
                    .iter()
                    .filter_map(|m| Some((m.login.to_string(), m.github_id?)))
                    .collect(),
                members: members.into_iter().map(|m| m.login.to_string()).collect(),
            })
        }
        None => None,
    };
    Ok((bypass, sign_in))
}
