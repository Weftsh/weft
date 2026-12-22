//! What a scenario gives its server's agent beyond the control plane and its repository.

use weft_agent::Agent;

use crate::world::Weft;

/// The scenario's agent, with what the scenario gives its server: its disk, the team's bucket, and its releases.
pub(super) fn equipped(world: &Weft, mut agent: Agent, data: &std::path::Path) -> Agent {
    // Its disk is the scenario's: roomy, until a step fills it (decision 0185).
    agent = agent.with_disk(world.disk.gauge());
    // A Dockerfile's image is built by a builder that runs nothing (decision 0077), unless the scenario's server has none.
    if !world.server_without_images {
        agent = agent.with_images(super::smoke::ChromeImages);
    }
    // Where the control plane names a release, the server takes releases itself (decision 0069).
    if let Some(published) = &world.published {
        agent = agent.with_releases(published.installed(data));
    }
    // Where the scenario publishes Node and package managers, the server fetches each repository's own (decision 0090).
    if let Some(published) = &world.runtimes {
        agent = agent.with_toolchains(super::runtimes::toolchains(published, data));
    }
    // The team's bucket, if it connects one, is in memory: the agent opens it with what the control plane hands it.
    if let Some(buckets) = world.buckets.clone() {
        agent = agent.with_buckets(move |bucket| {
            let place = weft_domain::BucketPlace::parse(
                &bucket.endpoint,
                &bucket.region,
                &bucket.bucket,
                Some(&bucket.prefix),
            )
            .map_err(|e| e.to_string())?;
            let team = weft_domain::TeamId::first();
            weft_ports::Buckets::open(
                &*buckets,
                &team,
                &place,
                &bucket.access_key_id,
                &bucket.secret_access_key,
            )
        });
    }
    agent
}
