//! Placing apps on servers as their agents ask for work (PRD, "Servers and placement"; decision 0024).
//!
//! An app is a project's production, or its previews. When a server asks for work, every app with a build
//! waiting is either placed already, or placed now: `weft_domain::place` picks the server with the most free
//! memory, and if that is the server asking, the placement is recorded with a compare-and-set
//! (`ServerStore::place`). The server then builds only apps placed on it, by whichever placement won, so two
//! servers that both read an app as unplaced never both build it (`specs/tla/Placement.tla`). Only the app's
//! team's servers are weighed (decision 0041): a server of another team never asks about this team's builds,
//! so choosing it would leave the app unbuilt for ever.

use std::collections::BTreeSet;

use weft_domain::moves::with_bookings;
use weft_domain::spreads::with_spreads;
use weft_domain::{
    EnvTarget, Job, Need, NoPlacement, Placement, ProjectId, ServerCapacity, ServerId, Spread, TeamId,
    capacities, place,
};
use weft_ports::{Clock, MoveStore, ServerStore, ServerStoreError, SpreadStore};

/// The app a job builds: its project, and production or previews, as its deploy was made (decision 0065).
pub fn app_of(job: &Job) -> (ProjectId, EnvTarget) {
    let (project, environment) = job.kind.app();
    (project.clone(), environment)
}

#[derive(Debug)]
pub struct Placing<'a, S: ?Sized, C: ?Sized> {
    pub servers: &'a S,
    pub clock: &'a C,
}

impl<S: ServerStore + MoveStore + SpreadStore + ?Sized, C: Clock + ?Sized> Placing<'_, S, C> {
    /// The server an app's next build would go to, or why it would wait: the server it is placed on, or the
    /// one placement would choose now. Reads only, so a dry run places nothing.
    pub async fn server_for(
        &self,
        team: &TeamId,
        project: &ProjectId,
        environment: EnvTarget,
    ) -> Result<Result<ServerId, NoPlacement>, ServerStoreError> {
        let spreads = self.servers.spreads().await?;
        let placements = self.servers.placements().await?;
        if let Some(placed) =
            placements.iter().find(|p| &p.project == project && p.environment == environment)
        {
            return Ok(Ok(placed.server.clone()));
        }
        Ok(place(&Need::for_environment(environment), &self.room(team, &placements, &spreads).await?))
    }

    /// The room each of `team`'s servers has beside `placements`, what booked moves hold on it and `spreads`.
    async fn room(
        &self,
        team: &TeamId,
        placements: &[Placement],
        spreads: &[Spread],
    ) -> Result<Vec<ServerCapacity>, ServerStoreError> {
        let records = self.servers.list(team).await?;
        let room = capacities(&records, placements, None, self.clock.now());
        let room = with_bookings(room, &self.servers.moving().await?);
        Ok(with_spreads(room, spreads))
    }

    /// Places `project`'s production if it is placed nowhere, for a deployment made as a preview that production
    /// comes to serve: on the server of the previews, which has its build, if production fits there; else where a
    /// production deploy would go; and where that is nowhere, with the previews all the same, whose server runs it
    /// already.
    pub(crate) async fn place_production(
        &self,
        team: &TeamId,
        project: &ProjectId,
    ) -> Result<(), ServerStoreError> {
        let environment = EnvTarget::Production;
        let spreads = self.servers.spreads().await?;
        let placements = self.servers.placements().await?;
        let mut its = placements.iter().filter(|p| &p.project == project);
        if its.clone().any(|p| p.environment == environment) {
            return Ok(());
        }
        let previews = its.next().map(|p| p.server.clone());
        let need = Need::for_environment(environment);
        let room = self.room(team, &placements, &spreads).await?;
        let there: Vec<_> = room.iter().filter(|c| Some(&c.id) == previews.as_ref()).cloned().collect();
        let chosen = place(&need, &there).or_else(|_| place(&need, &room)).ok().or(previews);
        if let Some(server) = chosen {
            let (project, placed_at) = (project.clone(), self.clock.now());
            let memory_mb = need.memory_mb;
            self.servers.place(Placement { project, environment, server, memory_mb, placed_at }).await?;
        }
        Ok(())
    }

    /// The apps among `waiting`'s (all of them `team`'s) that `server`, one of `team`'s, may build now: those
    /// placed on it, and those it is the best of the team's servers for, which are placed on it on the way
    /// unless another server placed them first.
    pub async fn apps_for(
        &self,
        server: &ServerId,
        team: &TeamId,
        waiting: &[Job],
    ) -> Result<BTreeSet<(ProjectId, EnvTarget)>, ServerStoreError> {
        let now = self.clock.now();
        let spreads = self.servers.spreads().await?;
        let mut placements = self.servers.placements().await?;
        let records = self.servers.list(team).await?;
        // The room a booked move holds on its target is not free (decision 0071), nor what a spread holds (0178).
        let moving = self.servers.moving().await?;
        let mut apps: Vec<(ProjectId, EnvTarget)> = Vec::new();
        for app in waiting.iter().map(app_of) {
            if !apps.contains(&app) {
                apps.push(app);
            }
        }
        let mut mine = BTreeSet::new();
        for (project, environment) in apps {
            let placed = placements.iter().find(|p| p.project == project && p.environment == environment);
            let on = match placed {
                Some(placement) => placement.server.clone(),
                None => {
                    let need = Need::for_environment(environment);
                    let room = capacities(&records, &placements, Some(server), now);
                    let room = with_spreads(with_bookings(room, &moving), &spreads);
                    if place(&need, &room).ok().as_ref() != Some(server) {
                        continue;
                    }
                    let mine = Placement {
                        project: project.clone(),
                        environment,
                        server: server.clone(),
                        memory_mb: need.memory_mb,
                        placed_at: now,
                    };
                    // The compare-and-set: whichever placement is there afterwards is the one that counts.
                    // Nothing placed: the server stopped standing active since it was read.
                    let Some(won) = self.servers.place(mine).await? else { continue };
                    placements.push(won.clone());
                    won.server
                }
            };
            if &on == server {
                mine.insert((project, environment));
            }
        }
        Ok(mine)
    }
}

#[cfg(test)]
#[path = "placing_tests.rs"]
mod tests;
