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
- **A root of the build's own**, with what is named below in it and nothing else of the server. buildah does not hold a
  step to the folder of the cache it mounts, so what buildah itself does not see is what holds, whatever a Dockerfile
  asks for.
- **No sign-in to a registry.** Only a pull is given those, and no step runs in one (below).
- **A Dockerfile that is always called `Dockerfile`**, a copy in a folder of the run's own: by what a file is called
  buildah decides how to read it. A link out of the project is refused, and a Dockerfile path that ends in `.in` is
  refused as it is set. The agent makes the copy, so one larger than 32 MB, or that is no file, is refused too.
- **No wall, no build.** Where pasta cannot make the network the build fails and says so. An app from a Dockerfile runs
  only where runc and pasta do (0077), so no server that ran one loses it.

**What a build finds in its root**, and so what a step may come by:

| It may read | It may change |
| --- | --- |
| The server's programs (`/usr`, `/bin`, `/lib`) and settings (`/etc`, without `/etc/weft`), as the agent's user may | The store of its project's production, or that of its previews: `store/`, `run/` and `tmp/`, where the cache mounts are |
| `/sys` and `/proc/sys` | Its checkout, and the folder its image goes to |
| The stores of the base images it starts from | An empty `/tmp`, `/var/tmp`, `/run`, `/dev/shm` and home of its own |
| How registries are reached, with each sign-in and client key blank | A few devices (`null`, `zero`, `full`, `random`, `urandom`, `tty`, `fuse`) |
| Its Dockerfile and build arguments | `/proc` of its own processes, and its own cgroup |

What it reads is mounted read-only, each mount inside too. Not there at all: any other project's store or this one's of
the other kind, a store's lock and what Weft notes of it, other builds' folders in `/tmp`, the agent's data folder and
settings, homes, `/var`, `/run`, other users' processes. Two things stay as wide as the agent's user has them. An agent
run as root, which Weft's install does not make, shows a step what root reads in `/etc`. For it
`/etc/containers/networks` is made first, as buildah did for itself: behind the wall it cannot. And where the agent has
no cgroup v2 of its own to make a build's in (cgroup v1, or a unit with no `Delegate`), a step finds the server's
cgroups, to change those its user may.

What buildah is asked of a store after a build (`inspect`, the prune) runs in such a root too, with no network: the
store's files are the steps' to write, and buildah does as they say.

**Each project's production and its previews have a store of their own**, `image-builds/<project>.<kind>` in the agent's
data folder: layers, the images a Dockerfile may name, and cache mounts, which buildah keeps in `TMPDIR` by their target
alone. They are apart as the build cache is (0079), and warm from one build to the next as before.

**Each base image has a store of its own**, `image-builds/base/<name>`, by the name a Dockerfile gives it. It is pulled
once for the server, and is mounted read-only for the builds that read it: only its pull writes it. buildah takes a short name for whichever image it has
whose name ends in it, before it asks a registry, in a `FROM`, a `COPY --from` and a step's mount alike, so what a build
is given decides what its names mean:

- **A build is given the stores of the base images its own Dockerfile names**, and of those that what its project's and
  kind's builds left is made from. No other is in its sight, by any name.
- **Nothing but what the registry has by a name ever goes in that name's store.** The pull runs on that store alone, so
  buildah has no other image to take for it either.
- **No reading of a Dockerfile decides what is safe.** One that Weft reads otherwise than buildah does gets a store it
  has no use for, or none. What has none (an archive in the checkout, which says itself what it is called, an image for
  another platform than the server's, a name put together in a way Weft does not read) the build brings into its
  project's own store, or fails to (`crates/adapters/buildah/src/bases.rs`).
- **An image a registry gives only to who signs in is had by the pull**, which has the user's sign-ins (`~/.docker`,
  `~/.config/containers`, `$XDG_RUNTIME_DIR/containers`) and runs nothing of the project's. So an image that a `COPY
  --from` or a mount names, and one with `--platform` as the server's own, are pulled so too. What the build has to bring
  itself, as above, it now asks for as anyone: a private one of those fails, as the registry says.
- **Which base images a store reads is kept in it** until a prune leaves nothing made from them. buildah stops at a layer
  whose base image it is not given, whatever the Dockerfile says by then, so a project that moves to another base image
  needs both for a build.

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
- **Two base images that share layers keep them twice**, and two spellings of one name (`node:22` and
  `docker.io/library/node:22`) are two. Of the 398 MB the registry sends for `node:20`, 348 MB are the Debian and the
  build tools below Node, and of the 71 MB of `node:20-slim`, 28 MB are Debian (22 December 2026, compressed): that is
  what each further image made on the same ones takes again, once for the server, and pulls again, once.
- The layers of production's build are not lent to previews: they hold what its build arguments made, secrets among
  them.

A project's store that no build has used for 30 days is removed whole. So is a base image's, once no project's store
reads it: which do is looked at while no build uses it, as a build notes that its project reads one before it lets go of
it (`specs/tla/ImageStores.tla`). Where the disk is under its floor (0185), a base image that no project's store reads
goes at once, the one unused longest first, until there is room, before any build kept on the server. A store is moved
out of the builds' way before it is removed, so one whose removal was cut short is never taken for a whole one.

## Why not

- **buildah's own network for steps (`--network=private`)**: an `ADD` and a `FROM` are still fetched from the server's,
  and a step may ask for the host's by name.
- **buildah in a container of runc's**: a container in a container needs calls the build profile refuses (0188), and the
  whole of buildah's tree copied or mounted in.
- **Separate stores without hiding the data folder**: an image can be named by the path of the store or the folder that
  holds it, whichever store a build is given.
- **One store for every base image, each pulled by its full name**: an image one Dockerfile names is still what another's
  short name finds, in what Weft does not read (`COPY --from`, a mount) or while the registry is out of reach.
- **Base images by their full names** (`docker.io/library/node:22` for `node:22`), so that two spellings share a store:
  Weft would say what a short name means, where buildah does. Ubuntu's own list has `fedora` and `centos` in registries of
  their own (`/etc/containers/registries.conf.d/shortnames.conf`), and a project that builds on one of them would start
  from another image from one deploy to the next.
- **buildah's `id=` on every cache mount, by project**: Weft would have to rewrite Dockerfiles, and one line it read
  otherwise than buildah would open it again.
- **Refusing a Dockerfile whose cache `id` holds a `/` or `..`**, as a second lock: a path is what an honest one holds (the
  default is the target's), a variable is put in after Weft has read it, and a base image's `ONBUILD` brings steps that no
  Dockerfile shows. It would refuse honest builds and miss the others.
- **Hiding folder by folder** (the agent's data folder, `/tmp`): what nobody thought to hide is in sight.
- **A read-only base store alone**: a step would still read what the agent's user can.

## Held by

`crates/adapters/buildah/src/wall_tests.rs`, from inside real builds: a step that asks for the host's network reaches
neither a page on the server's loopback nor the metadata addresses, an `ADD` and a `FROM` of the loopback are not
fetched, another project's image cannot be named by its path, a build finds no cgroup but its own, and nothing starts
where the wall does not stand. `reach_tests.rs`: with every shape of mount that asks for more than its own folder, a step
changes no base image another project starts from, finds nothing of another build, of production or of the server, and
every mount it could write is its own.
`build_tests.rs`: a Dockerfile reads no file but its project's, and a project's caches are its own and warm; a short name
in a `FROM`, a `COPY --from` or a mount never finds an image another project's Dockerfile named, or a preview's; a base
image is pulled once for the server; and a project builds on after it moves to another. `installed_tests.rs`: all of it
where the home of the agent's user is its data folder, as Weft's install has it, where a step finds the registries'
settings without the sign-ins, and a pull finds both.
`capped_tests.rs`: every controller a build is given has a hard limit, buildah starts one cgroup down, and what a gone
agent left is stopped. `prune_tests.rs`: a build stopped at its time leaves nothing running, not even a step in a
session of its own; a base image's store goes after a month, or when the disk is short, and never while a build uses it
or a project's store reads it, with two prunes at it as often as they can while builds come and go, as
`specs/tla/ImageStores.tla` has it. The `ImageBuilder` contract: no builder reads what another project's or kind's
builds left.

Not tried here: AppArmor, which this sandbox has none of. On Ubuntu 26.04, where pasta has a profile, CI's run of these
tests is the proof. The VM test (0124) now deploys an app with a Dockerfile, a step of it on the internet, on each
supported system: on 24.04 it is the only proof.
