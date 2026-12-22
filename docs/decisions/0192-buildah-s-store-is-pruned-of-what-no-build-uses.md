# 0192: buildah's store is pruned of what no build uses

Date: 2026-12-20. Status: accepted. Adds to decisions 0077 (apps built from a Dockerfile with buildah) and 0185 (a
server keeps a floor of free disk).

## Question

Every build of a project moves the project's tag (`localhost/weft-<project>`) to the image it made, so the next build
starts from its layers (0077). The image the tag named before stays in buildah's store with no name, with its layers,
and so does the working container of a build stopped at its timeout or with the agent. Nothing removed them, so a
server that builds Dockerfiles filled its disk one build at a time, and the floor of free disk (0185) only removes
builds Weft kept in its data folder, not what buildah keeps in its own store.

## Decision

- **What goes**: `buildah rmi --prune` removes the images with no name that no named image is built on and no
  container uses: the earlier builds of each project. Every image with a name stays: each project's latest, so its next
  build reuses its layers, the intermediate layers it shares with them, and the base images, which are named.
  `buildah prune --all` is not used: it removes the base images too, and builds never pull (`--pull=false`), so every
  later build would fail with "image not known".
- **Working containers** a stopped build left are removed (`buildah rm`) only while no build is under way.
- **Never while a build is under way**: between two steps, a layer a build made and has not yet built on can be named
  by nothing and used by no container, and pruning it fails that build ("image not known"). Prunes, and the start and
  end of each build, share one lock in the agent's process, and a prune asked for while a build is under way does
  nothing; the end of the last build under way prunes.
- **When**: after every build, whether it succeeded, failed or timed out; after every build job; every hour while no
  job is worked on, for what a build stopped with the agent left; and at every look that finds the disk under its floor,
  before any build kept here is removed and before any app is stopped.
- **Never fails a build**: buildah missing, failing or taking longer than 5 minutes is said on the agent's error output
  and otherwise ignored. An image a build under way uses is kept by buildah itself, and the next prune takes it.

## Held by

`weft-adapter-buildah`'s `prune_tests`, against real buildah and stores of their own: earlier builds' images go and the
project's and its base stay, a build under way keeps its working containers and finishes while pruning is asked for, a
working container a stopped build left goes once no build is under way, a build stopped at its timeout says so and
leaves nothing, and buildah missing or failing breaks neither a prune nor a build. The agent's `image_prune_tests`:
under the floor the store is pruned before any build kept here goes, nothing is pruned above it, and it is pruned once
an hour while idle.

Changed 21 December 2026: there is a store for each project's production and one for its previews (decision 0220), so a
build under way holds up the pruning of its own store alone, by a lock in the agent's data folder, no longer in `/tmp`.
A store is pruned only when a build has used it since it last was, and removed when none has for 30 days.

Changed 22 December 2026: base images no build starts from any more go too, cache mounts have a limit, and under the
floor of free disk whole stores go before an app is stopped, once no build that could be removed is left. What goes when,
and what it costs, is in decision 0220, "What it may keep".
