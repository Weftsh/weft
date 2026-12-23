# 0233: How much a request to a function may carry

Date: 2026-12-22. Status: accepted.

## Question

Vercel refuses a request to a function whose body is over 4.5 MB before the function runs, so code written for Vercel
reads a body whole (`await request.json()`) with no check of its own. Weft calls each function as Vercel calls it
(decisions 0023 and 0135), but one process runs every function of a project, and only a function given Vercel's
helpers was held to those 4.5 MB: any other read what it was sent, however much, into the memory all of them share.
What keeps one visitor's upload from ending the others' requests, and what of the projects that take uploads over 4.5
MB today?

## Decision

- **The memory is bounded, not the upload**: the bodies of all requests to a project's functions may hold a quarter of
  the memory their process may use, all of them together. Vercel's 4.5 MB for everyone was tried first and turned
  down: it would have refused uploads that work.
- **An eighth of that quarter is for small bodies alone**, up to 1 MB each, so that large uploads never close an app
  to its forms and webhooks. Large ones have the rest: 112 MB in production (512 MB of memory), 56 in a preview (256).
  That is the most one body may be, too.
- **A body that could never fit is answered 413; one that comes while others hold the room, 503 with `Retry-After`.**
  Its function is told at once that the rest will not come, as Node tells it of a visitor who leaves half way, and
  what it had is given back.
- **A body whose end is a long time coming gives way.** Room held by what has come of a body, and never more of it, would
  let one visitor close the app to everyone's requests by sending all but the end of many. So when one comes that there
  is no room for, the bodies that have fallen behind go first, the largest first, until there is: those that sent
  nothing for five seconds, or, those apart, came slower than 256 KB a second on the whole. Each is answered 408 and
  its function told. With room for all, none is hurried, however slow its visitor; and one that has come whole is its
  function's for as long as it takes.
- **Bytes are counted as they arrive**, by the host that runs the function (`request-bodies.mjs`), never by the length
  a visitor says. The host reads its container's limit each time, as the agent raises it for a preview made
  production. A share is given back once the function has returned and its answer has gone; five minutes after its
  visitor left (decision 0023), or at its `maxDuration`, for a function that never returns.
- **A body a function takes as a stream is not counted**: `request.body`, or `req.pipe` and `pipeline`, to pass it on
  to a bucket say. The host holds none of it, whatever its size.
- **A project says another number for one body in `platform.json`**: `"functions": { "api/upload.ts": { "maxBodySize":
  200 } }`, in MB, more or less. The first rule that names the function and sets one is its limit, as with
  `maxDuration`; it is held to it as a stream too, and the helpers count to it in place of their 4.5 MB. One above
  what there is room for goes through once no other large body is there. It is not read in `vercel.json`, where Vercel
  has no such key and stops a deploy for one: Weft says so in a warning there.
- **An app's own server is held to none**: a framework's, Express, a Procfile's or a Dockerfile's. It is the project's
  own code that listens, as it would be on any server.

## Consequences

- Refused now and not before, from a project's next deploy: a body over 112 MB (56 in a preview) that its function
  reads whole; and a large one that comes while others hold the room, which the visitor sends again.
- Whoever goes on sending can still hold others off: one body of 112 MB that keeps up 256 KB a second keeps out those over
  1 MB, and some 2 MB a second keeps out every one. Its firewall's addresses and rate limit (decision 0056) are for them. A visitor on a slow line may be asked to
  send again while an app is that busy, and so may one whose function is slow to take what they send.
- The host cannot tell a function that keeps every piece from one that lets each go, so one that takes Node's request
  by its `data` events or in a `for await` loop, as some upload parsers and frameworks' adapters do, is counted as
  holding it all. A project whose uploads are larger says `maxBodySize`, or takes them by `pipe`.
- What a function keeps of a stream is its own to bound, or its project's with `maxBodySize`; one set near the memory
  itself is the project's own word too.
- Functions given to Bun beside others on Node (decision 0159) run in a second process, which counts its own.
- A file is best sent to the team's bucket by a signed URL (`weft blobs`, or `@weftsh/app`), past the functions
  altogether.
