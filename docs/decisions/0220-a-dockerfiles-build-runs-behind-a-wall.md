# 0220: A Dockerfile's build runs behind a wall of its own

Date: 2026-12-22. Status: accepted.

## Question

An app, a build command and a one-off command each run in a container with a network of its own (decision 0166) that
no cloud's metadata service answers (0179). A Dockerfile's build did not: buildah ran as the agent's user in the
server's own network, saw the files that user sees, and kept every project's layers and cache mounts together. What may
a Dockerfile's build reach?

## Decision

**buildah itself runs behind the wall, not its steps alone.** It is buildah that fetches an `ADD` and pulls a `FROM`,
and buildah that hands a step the network it asks for. The wall is raised around one run of buildah and goes with it
(`crates/adapters/buildah/src/wall.rs`, `wall.sh`):

- **A network of the build's own**, made as an app's is, from one description of both
  (`weft_domain::container_network`): pasta joins it to the server's, so the internet, the server's DNS and a proxy on
  its loopback are reached as before; the server's loopback and what no container may reach (0179) are refused in it
  before buildah starts. buildah is told `--network=host`: the wall's network is the host's as far as it knows.
- **Mounts of the build's own**, in which the agent's data folder holds only what the build is given: its checkout, the
  folder its image goes to, its stores and the user's registry settings.
- **A Dockerfile that is always called `Dockerfile`**, a copy in a folder of the run's own: by what a file is called
  buildah decides how to read it. A link out of the project is refused, and a Dockerfile path that ends in `.in` is
  refused as it is set.
- **No wall, no build.** Where pasta cannot make the network the build fails and says so. An app from a Dockerfile runs
  only where runc and pasta do (0077), so no server that ran one loses it.

**Each project's production and its previews have a store of their own**, `image-builds/<project>.<kind>` in the agent's
data folder: layers, the images a Dockerfile may name, and cache mounts, which buildah keeps in `TMPDIR` by their target
alone. They are apart as the build cache is (0079), and warm from one build to the next as before. Beside them one
store holds base images, pulled once for the server, which every build reads and none writes. Only an image named as a
registry's goes there, asked of the registry alone (`crates/adapters/buildah/src/bases.rs`): an archive in a checkout says
itself what it is called, and would have been every project's `node:22`.

**A build is held to its limits whole, and stopped whole.** To the CPU share and soft memory ceiling of 0194 come a hard
memory limit (`memory.max`, half-way from the soft one to all the server has) and 4,096 processes (`pids.max`), as a
build command has. buildah starts in a cgroup inside the build's: runc makes a step's cgroup beside the one it is
started from, so until now every `RUN` ran outside the build's cgroup, held to none of 0194's limits. At the time limit
the whole cgroup is killed at once (`cgroup.kill`), whatever session a step moved to, and an agent that starts stops
the builds the one before it left.

## What it costs

Measured on this sandbox's four shared cores with buildah 1.33.7, rootless, running `wall.sh` and buildah from a shell
as the adapter does, not through the adapter:

- The wall is up in about 50 ms. A cached four-step build took 0.94 to 0.99 s without it and 0.98 to 1.10 s with it.
- With a store of its own in place of one every project's images are in, the same cached build took 0.41 s.
- A store is pruned once after a build, not twice, and only when a build used it.
- **Once, after the upgrade, a project's next production build and its next preview's start with no layers kept**, and
  the first of them on each base image pulls it. The store everything shared before is removed from the agent's data
  folder; where the agent's home is elsewhere, `buildah rmi --all` clears it by hand.
- The layers of production's build are not lent to previews: they hold what its build arguments made, secrets among
  them.

A store no build has used for 30 days is removed whole.

## Why not

- **buildah's own network for steps (`--network=private`)**: an `ADD` and a `FROM` are still fetched from the server's,
  and a step may ask for the host's by name.
- **buildah in a container of runc's**: a container in a container needs calls the build profile refuses (0188), and the
  whole of buildah's tree copied or mounted in.
- **Separate stores without hiding the data folder**: an image can be named by the path of the store or the folder that
  holds it, whichever store a build is given.
- **buildah's `id=` on every cache mount, by project**: Weft would have to rewrite Dockerfiles, and one line it read
  otherwise than buildah would open it again.

## Held by

`crates/adapters/buildah/src/wall_tests.rs`, from inside real builds: a step that asks for the host's network reaches
neither a page on the server's loopback nor the metadata addresses, an `ADD` and a `FROM` of the loopback are not
fetched, another project's image cannot be named by its path, and nothing starts where the wall does not stand.
`build_tests.rs`: a Dockerfile reads no file but its project's, and a project's caches are its own and warm.
`capped_tests.rs`: every controller a build is given has a hard limit, buildah starts one cgroup down, and what a gone
agent left is stopped. `prune_tests.rs`: a build stopped at its time leaves nothing running, not even a step in a
session of its own. The `ImageBuilder` contract: no builder reads what another project's or kind's builds left.

Not tried here: AppArmor, which this sandbox has none of. On Ubuntu 26.04, where pasta has a profile, CI's run of these
tests is the proof; on 24.04 the VM test (0124) is.
