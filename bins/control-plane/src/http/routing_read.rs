//! All that a team's routing tables are made of, read once for as many of its servers as are asked about: each server's
//! table is then built from it with no store (`routing_table::table_of`). Everything in it is the team's own (decision
//! 0041), and read in as many reads however many projects the team has and however many servers ask (decision 0162).

use std::collections::BTreeSet;
use std::sync::atomic::Ordering;

use weft_adapter_postgres::RoutingPlaces;
use weft_application::{Lingering, lingering_by, pinned_among};
use weft_contracts::{BypassDigest, PreviewSignIn};
use weft_domain::network::Network;
use weft_domain::{
    AppSay, CloudServer, CustomDomain, EdgeRecord, Move, OurDomains, Placement, Project, ProjectId,
    ServerApps, ServerId, ServerRecord, Spread, TeamId,
};
use weft_ports::{AppStateStore, BypassStore, DeploymentStore, MoveStore, NetworkStore, Routed};

use super::agent::unavailable;
use super::failure::Failure;
use super::routing_published::{Published, published};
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
    /// Reads `team`: where its apps are first and at one moment, then who may open them and what they serve. What its
    /// servers said of their apps is read only where a production spreads.
    pub(super) async fn read<S: Stores>(state: &AppState<S>, team: &TeamId) -> Result<Self, Failure> {
        let RoutingPlaces {
            mut projects,
            takedowns,
            mut domains,
            mut says,
            mut placements,
            mut spreads,
            moving,
            last_off,
            servers,
            edge,
            made,
        } = S::routing_places(state, team).await.map_err(unavailable)?;
        // A project taken down has no routes, so no server serves or runs it (decision 0089).
        projects.retain(|project| !takedowns.iter().any(|takedown| takedown.project == project.id));
        let ids: Vec<ProjectId> = projects.iter().map(|project| project.id.clone()).collect();
        let up: BTreeSet<&ProjectId> = ids.iter().collect();
        domains.retain(|(_, project)| up.contains(project));
        says.retain(|app| up.contains(&app.project));
        placements.retain(|placement| up.contains(&placement.project));
        // A private project never spreads (decision 0167): were a spread of one left over, it would run nowhere but its
        // home.
        let open: BTreeSet<_> = projects.iter().filter(|p| !p.access.private).map(|p| &p.id).collect();
        spreads.retain(|spread| &spread.team == team && open.contains(&spread.project));
        let pinned = pinned_among(&domains, state.names_published.load(Ordering::Relaxed));
        let lingering = lingering_by(last_off, &pinned, &placements, &servers);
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
            edge: edge.map(|edge| (edge, made)),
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
