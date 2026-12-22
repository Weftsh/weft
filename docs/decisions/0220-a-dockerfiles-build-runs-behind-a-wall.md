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
store holds base images, pulled for the server and not for each project, which every build reads and none writes. Only an image named as a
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

## How old a base image may be

(Added 22 December 2026.) A tag moves: `node:22` is another image every week or two, often for a security fix in it. A
base image was pulled once and looked for again only after 30 days without a build, so an app deployed every day
stayed on what the tag was the first time. Now the first build that starts from it a day or more after its registry
was last asked asks again (`buildah pull --policy always`), and builds on what the tag is by then
(`crates/adapters/buildah/src/pull.rs`). The time of asking is in the image's mark beside the store, written before
asking, so it is once a day for a server and a tag, however it goes and however many builds there are.

- **What it costs**, against a registry on the loopback here: 0.24 s where nothing changed, which reads the manifest
  and the image's settings and none of its layers, with the way to the registry on top. A newer image is fetched as
  the first one was, for 5 minutes at most, and every step of the build runs again on it.
- **A registry that does not answer within 5 seconds, refuses, or limits how often it is asked** leaves the image that
  is there in use, and the build's log says so and why. A build waits for one that does not answer once, whatever
  number of images it starts from.
- **An image named by its digest is never asked for again**: that is how to stay on one.
- **An image builds pull into the project's own store**, which a `COPY --from=` or a `FROM ${BASE:-node:22}` names, is
  asked for again the same way. One with a `--platform` buildah asks for at every build, as it did.

`--pull=ifnewer` was not taken: buildah 1.33.7 says nothing where the registry refuses, so the log could not either,
and waits for as long as it likes where one hangs or answers 429, which it takes as a wish to be asked again later.

Only a build asks. An app that nobody deploys runs on the image it was built with, whatever has been fixed since.

## What it may keep

A store no build has used for 30 days is removed whole. (Changed 22 December 2026: what follows. A cache mount had no
limit, a base image was never removed, and however short the disk nothing of a store used in the last 30 days went.)

- **Cache mounts.** After a build, a store's go whole once they take more than a build command's cache may, 5 GB (one
  figure for both, `BUILD_CACHE_LIMIT_BYTES`, 0155), and the build's log says so.
- **Earlier stages.** The layers of the last build's earlier stages stay, up to the same 5 GB again; those of builds
  before it go (0192, as changed 22 December 2026).
- **Base images.** One goes once no build has started from it for 30 days and nothing stands on it. The month alone is
  not enough: a project's store holds only the layers its own builds made and reads those below from the store of base
  images, and with one gone every later build in that store fails, whatever its Dockerfile starts from by then. A project
  that has left a base image, and whose builds have failed since, still holds the image made from it. So which layers
  each store stands on is read from buildah's own index of it, a layer two base images share stays with the last of them,
  and nothing goes while a store cannot be read (`crates/adapters/buildah/src/base_images.rs`). One that builds still
  call by another of its names stays. What was due and stays is looked at again a day later, not at every look under the
  floor.
  An image whose name a registry has given to a newer one goes sooner, as soon as nothing stands on it, since no build
  starts from it again. Until then it is called `localhost/weft-left:<id>`: with buildah 1.33.7 an image with no name is
  removed along with the last one made from it, though a project's own image stands on it too, and a project's prune
  fails at it ("cannot remove read-only image").
- **Where the disk is short** (0185), once no build of an app's is left to remove: stores go whole, the one unused
  longest first, until there is room, and the base images last, only when no store is left that could stand on them.
- **Never from under a build.** Each holds its own store and that of the base images until it ends, and what removes
  either has it alone or leaves it.
- **Never half.** A store, or a cache mount, is first renamed to one no build looks for (`image-builds/removed-<n>`) and
  removed from there, while the next build starts in a new one. Removed in its place and cut short, by the agent
  stopping or the server restarting, what was left passed for whole: with buildah 1.33.7 a store that lists an image and
  has lost its layers fails every later build in it ("layer not known"), and pruning does not mend it. What a removal
  cut short leaves goes at the next prune. A prune command that takes longer than its 5 minutes (0192) is stopped with
  all it started, so nothing of it goes on in a store that a build has by then.

All of it is made again, so what it costs is time: a build whose cache mounts were dropped fetches its packages again,
one whose store went runs every step, and the first on a base image that went pulls it. A server that builds from
Dockerfiles and has no room to spare pays that at each deploy; it paid with a stopped app before.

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
`base_images_tests.rs` and `prune_tests.rs`: an unused base image goes, one that a project's image stands on stays and
the project builds on, one whose name moved on goes with the last thing that stands on it and with no other image, cache
mounts past the figure go and those within it are warm, stores go in order until there is room, and after a removal cut
short, layers first, the project and the base images build as before. `pull_tests.rs`, with a registry behind the wall: a
tag that moved reaches the first build a day later and not one before, one that hangs, refuses or limits the rate leaves
the image there in use and is not asked again, and a digest never is. `capped_tests.rs`:
every controller a build is given has a hard limit, buildah starts one cgroup down, and what a gone agent left is
stopped. `prune_tests.rs`: a build stopped at its time leaves nothing running, not even a step in a session of its own.
The `ImageBuilder` contract: no builder reads what another project's or kind's builds left.

Not tried here: AppArmor, which this sandbox has none of. On Ubuntu 26.04, where pasta has a profile, CI's run of these
tests is the proof; on 24.04 the VM test (0124) is.
