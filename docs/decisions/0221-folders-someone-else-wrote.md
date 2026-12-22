# 0221: Folders someone else wrote are touched by descriptors, in one crate

Date: 2026-12-21. Status: accepted.

## Question

The agent, root on most servers, removes, copies, packs, hands over, measures and reads folders that a repository, a
build or a running app wrote. Each place did it its own way, most by path: `std::fs::remove_dir_all`, `cp -a`, `tar`'s
`append_dir_all`, a `create_dir_all` in the checkout. Whoever wrote the folder chose every name in it, links among them,
may be changing it still, and can make it deeper than a stack or a process's open files go. Where is this done once, so
that what the agent does in such a folder stays in it?

## Decision

- **A crate of its own, `weft-folders`** (`crates/folders`), in a layer of its own that adapters and binaries may use.
  Not in `weft-adapter-fs`: runc's and buildah's adapters need it as much as the agent does, and an adapter never
  depends on another. It needs only `rustix`, already compiled for all three.
- **By descriptors.** A folder is opened by its name in the one above it, never through a link (`openat`,
  `O_NOFOLLOW`), and what is done is done to what was opened. `Folder` reads (to a limit its caller names), writes
  (a new file renamed into place), renames, removes, walks, hands over and copies so; `remove` and `copy` take a path
  whose folders above are Weft's own.
- **Nothing recurses.** What is still to visit is a list, 32 folders at most are held open, and a folder let go of is
  found again as the parent of the one below and checked to be the same one. Names not yet visited are held to 64 MB.
- **Copies are made here, not by `cp`**: blocks shared where the filesystem can (`FICLONE`), else only what a file
  stores, so a file of holes takes no room.
- **A rule holds it** (decision 0130): `folder-by-path` finds a folder removed, copied or packed by path in the
  agent, the application and the adapters that handle such folders.

## Consequences

- A path a deploy may have is the system's own limit: one longer than 3,840 bytes is refused as a build is packed, by
  name (the archive is unpacked under a folder of its own). No package manager makes one.
- A pipe, a socket or a device in an app's folder is left out of a run's copy and a kept build; a socket used to stop
  the build from being kept at all.
- A folder only Weft writes (a release whose signature was checked, the arguments file of a build) may still be removed
  by path, and says why where it is.
