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
- **An image's filesystem** may hold a link on the way to `/etc`, as its app sees it: `folder_in_root` finds it as a
  process whose root the image is would (`openat2`, `RESOLVE_IN_ROOT`), and never out of it.
- **A deploy's own files** are read through `RepoFiles`, as before: nothing a link leads to outside the checkout. The
  project's root directory may no longer be such a link itself, nor its output directory or Dockerfile, looked at when
  the code is there and again once the build's commands have run: the build fails and names it. A link that stays in
  the checkout is followed. No file read so may be larger than 32 MB (`LARGEST_REPO_FILE`): the build fails and names
  the file, which is never taken for one that is not there. Nor is a file that is itself a link out of the checkout: a
  Dockerfile that was one had its repository served as a site, with no word of it.
- **Copies are made here, not by `cp`**: blocks shared where the filesystem can (`FICLONE`), else only what a file
  stores, so a file of holes takes no room.
- **Rules hold it** (decision 0130): `folder-by-path` finds a folder removed, copied, packed or unpacked by path in the
  agent, the application and the adapters that handle such folders, `read-without-a-limit` a file or stream read
  whole (a checkout's or an image's file, whichever way it is read), and `proc-off-linux` a `/proc` path in what the `weft` command is built of, which runs on macOS too.

## Consequences

- A path a deploy may have is the system's own limit: one longer than 3,840 bytes is refused as a build is packed, by
  name (the archive is unpacked under a folder of its own). No package manager makes one.
- A pipe, a socket or a device in an app's folder is left out of a run's copy and a kept build; a socket used to stop
  the build from being kept at all.
- A folder only Weft writes (a release whose signature was checked, the arguments file of a build) may still be removed
  by path, and says why where it is.
