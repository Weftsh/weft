# 0156: A build is seen at one path in its container, as Vercel builds at one

Date: 2026-12-09. Status: accepted.

## Question

Each revision is built in a folder of its own, `<data>/builds/<project>/<revision>`, and its containers saw it at that
path (decision 0062), so a revision ran where it was built. The caches a framework keeps between builds (decisions
0079 and 0155) are not all content: webpack's persistent cache records every module by its absolute path. Run by hand
(docs/e2e.md flow 134), a Next.js app's `.next/cache/webpack` named its last revision's folder 60,650 times and a
Gatsby site's `.cache/webpack` 17,805 times in one pack, and each build, seeing a folder no build had seen, wrote them
afresh: Gatsby's webpack steps took as long on its second build as on its first. Vercel builds every deployment at
`/vercel/path0`, so its second build's webpack finds what its first left. Where does a build see itself?

## Decision

- **In a container, a build is at `/weft/build`.** Each build command (decision 0062) is shown its checkout there and
  nowhere else, and runs there; the programs its dependencies installed are found there (each `node_modules/.bin`,
  decision 0145); any of its variables that names a path in the checkout names it there. An app's processes
  (decision 0047) see their build there the same way: their folder, and a variable naming a file in the build (the
  preload of decision 0137) name it at `/weft/build`. A one-off command (decision 0083) and a cron's command (decision
  0095), each run in a copy of a build, see the copy there. So a path a build wrote down is a path its app finds.
- **An app's container is shown its build at the server's path too**, read-write as before: a revision built before
  this change may have written that path into its files, and runs as it did.
- **The build's home and the runtimes Weft fetched stay at the paths they have on the server.** Each is the same for
  every build of a project (decisions 0079 and 0090), so a cache that names them finds them.
- **Not `/vercel/path0`.** An app that asks whether it runs on Vercel by its path would be told yes.
- **Without containers** (the process runtime of a laptop or a test), builds run where they are, as before.

## Consequences

- A project's second build reuses webpack's packs: Gatsby's and Next.js's webpack builds start from the first's.
- A build's log names `/weft/build` where it named the server's folder, and a project's revisions are told apart by
  their ids, not their paths.
- A build made on one server and run on another (decisions 0071 and 0094) is seen at the same path on both, whatever
  each server's data folder.
- A container with its build at two paths is snapshotted and restored as before: the snapshot tests (decision 0052)
  pass with it, with the server's mounts private and shared. A snapshot taken before the change, of a container with
  one mount of its build, is restored if CRIU takes it into the container this release makes; if not, the app starts
  afresh, as any app whose snapshot does not restore, and its next snapshot restores.
- A container is shown nothing it was not shown before: the same build, at a second path. The runtime service's pins
  (decision 0132) mount that build from what the service checked, at both paths.

## Why

- What a project moved from Vercel expects of its second build is Vercel's: a framework's own cache that finds its own
  entries. One path for every build is how Vercel gets it, and the only way a cache that records paths can hit.
- Seeing the build at one path when it runs, too, keeps a revision running where it was built, which decision 0062
  promised, now at a path that does not change between revisions or servers.
