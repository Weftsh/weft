# `ImageStores.tla`

## What it models

The stores a server builds images in (decision 0220; `crates/adapters/buildah/src/store.rs`, `prune.rs`): the builds of
two projects pulling one base image, noting in their own store that they read it, building on it and dropping the note,
two prunes looking who reads it and removing it whenever they have its store alone, a pull failing, and a build or a
prune stopping at any moment, which lets go of its locks

## What was checked

**Yes**, every CI run that touches a spec: every state of `ImageStoresMC` (427 of them), with liveness: a base image a
build noted is there until that build ends, no store is removed while a build uses it, and every build ends. Three
shortcuts must break: a prune that looks who reads the base image before it has its store alone and removes it by what
it saw, a build that lets go of the base image's store before it notes that it reads it (either way a prune takes it
from under the build), and a prune that takes no lock (it removes a store a build is in)
