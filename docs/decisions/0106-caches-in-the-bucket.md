# 0106: Image and page caches in the team's bucket

Date: 2026-12-07. Status: accepted.

## Question

The PRD's storage table keeps image optimisation in `image-cache/` and ISR in `isr/` in the team's bucket, with the
server's disk only as the fallback when no bucket is connected, and "Move an app between servers: restore from bucket,
all of the above". Decision 0022 kept the router's optimised images on the server's disk, and decision 0075 left
Next.js's ISR and image caches under the revision's `.next` on the server, both leaving the bucket for later. A server
that takes an app (a move, a new disk, a rebuild where the build is missing) started with empty caches: every image
was made again, and every page Next.js had rendered again went back to the build's prerendered copy until it was
rendered once more. What goes to the bucket, when, and how does it come back?

## Decision

- **What goes.** For each revision built on a server and routed to it: the router's optimised images
  (`<data>/image-cache/<project>/<revision>`, decisions 0022 and 0026) go under `image-cache/<project>/<revision>/router/`;
  Next.js's own optimised images (`.next/cache/images`) under `image-cache/<project>/<revision>/next/`; its fetch cache
  (`.next/cache/fetch-cache`) and the pages it renders again (`.next/server/app`, `.next/server/pages`) under
  `isr/<project>/<revision>/`, at the app's root directory. Of the files in its build, only those changed since the
  build was kept on the server (its `<revision>.deploy.json`) go: the prerendered pages are in the build already. An
  app from a Dockerfile has only the router's.
- **When.** Once a minute, on a thread of its own, from the agent's turn (as decision 0082's disk measure): what is new
  or changed since the last pass is sent, what the app removed and this server had (saw in a pass, or put back) is
  removed, and a manifest per area (`<area>/<project>/<revision>/manifest.json`) lists each file with its size and
  when it changed. A manifest is read again just before it is written and only this server's changes are applied, so
  two servers that briefly run one revision (an app moving) lose nothing of each other's. Without a bucket nothing changes: the caches stay on the
  server, as before.
- **How it comes back.** A server that takes a revision's build from the bucket (decision 0046) puts its caches back
  into it before its processes start, eight files at a time, each checked against its manifest's size and given back
  the time it last changed: Next.js reads a page's age from its file, so a page is exactly as fresh as it was where it
  was rendered. Caches are put back only into the very build they were made beside: a server that builds the commit
  again (no build in the bucket) starts with none, because another build's pages name another build's files.
- **Bounds.** A revision keeps at most 4,000 files and 256 MB in the bucket, none larger than 32 MB; what is beyond
  stays on the server, and the revision's log says so once. A walk looks at no more than 50,000 entries per folder.
- **An app's folder is not trusted.** The app may write its own folder while it runs, so a cache file could be a link
  to the server's own files, or a folder on the way could be swapped for a link between a look and a read. Each file
  is opened never through a link at its end and never waiting on a pipe (`O_NOFOLLOW`, `O_NONBLOCK`), and read only
  when `/proc/self/fd` names the very path it was looked for at, so nothing outside the app's folder ever reaches the
  bucket. What is put back goes through folders each looked at first, none a link, into a new file renamed into place,
  and only at a path made of the plain names a bucket key allows. (Changed 21 December 2026: both go by descriptors,
  each folder opened from the one above it, never a link: `0221-folders-someone-else-wrote.md`.)
- **The log says what happened**: "took its caches from the team's bucket: N files" as a build starts, "keeps its cached
  images and pages in the team's bucket" the first time a revision's caches are sent, and once when sending fails,
  until it works again.

## Why

- It is what the PRD promises: the caches live with the team, and a move restores "all of the above". An image is
  made once per revision, not once per server, and a page rendered again before a move is the page served after it.
- The caches stay Next.js's own (decision 0075): Next.js reads and writes its folders as it always does, and Weft only
  copies them between servers. A `cacheHandler` that Next.js calls for every read would put the bucket on the path of
  every request; copying once a minute keeps requests on the server's disk.
- Minutes, not instants: a page rendered in the last minute before a move is rendered once more on the next server,
  which Next.js's rules allow (a page is at most one revalidate period old).

## What this leaves for later

- A revision's caches are not pruned from the bucket when the revision is no longer routed, as its build in `images/`
  is not (decision 0046).
- One app's replicas run on one server (decision 0035), so a page rendered on one server reaches another when the app
  moves, not as it is rendered: replicas across servers would need Next.js's `cacheHandler` pointed at the bucket.
- The prerender functions of the Build Output API (ISR for frameworks other than Next.js) were not run (decision 0023).
  Decision 0148 keeps their answers at the router, in `<data>/page-cache/<project>/<revision>`, and in the bucket under
  `isr/<project>/<revision>/router/`.

## Changed 21 December 2026: the list is sealed, and code is never a cache

What is put back into `.next/server` lies beside the build's code. The manifest is now sealed by the control plane for a
server that runs the app, and holds each file's SHA-256, which a file put back must have (decision 0227). Of
`.next/server/app` and `.next/server/pages` only what Next.js renders is sent or put back: `.html`, `.rsc`, `.meta` and
`.body`, and a page's `.json`. A server an app has moved off sends its caches no more.
A manifest over 8 MB, or a file larger than its manifest says, is not used.
