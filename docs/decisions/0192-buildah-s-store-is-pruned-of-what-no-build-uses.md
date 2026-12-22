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

Changed 22 December 2026: what the last build used stays, its Dockerfile's earlier stages included. A stage that the
project's image is not built on (`FROM node AS deps`, whose files a later stage copies) has no name, so this prune
took its layers after every build, and the app's dependencies were installed again at each deploy. Measured through
the adapter on this sandbox's four shared cores, a two-stage Dockerfile whose first stage takes 10 s: its second
build, with only the second stage's files changed, took 13.4 s before and 2.6 s now.

- **Which they are** buildah says step by step in the build's log, whether it made a layer or found it, and nowhere
  else: its index does not tell what the last build found there from what no build has asked for in weeks, and a
  layer's age says neither. A step may print such a line too. Only an image the project's own store holds is taken for
  one, so it can keep some of its own and no more than the limit.
- **They are given names**, `localhost/weft-kept:built-<n>`, the last image of each stage, and what an older build
  used and this one did not loses its own, and goes. A build that fails or is stopped leaves the ones of the last that
  did not fail, and has what it used named `failed-<n>` until one succeeds.
- **The limit** is 5 GB for a project's production and 5 GB for its previews, the figure of the build caches (0155),
  counted beside the project's image and apart from its cache mounts, and 20 stages. Steps are kept in the order they
  ran for as long as they fit, and the build's log says how many were not. A server short of disk gives them up with
  the rest of the store, before it stops an app (0220).

Held by `last_build_tests.rs`.
