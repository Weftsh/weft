# 0044: A build's files are sent as Vercel sends them: gzipped, tagged, revalidated

Date: 2026-12-03. Status: accepted.

## Question

The router sent every file of a build as it was on disk, with no `ETag` and no `Cache-Control`, so a browser
fetched every byte of every page and script on every visit. Vercel compresses what a browser takes and answers
a file the browser has with `304`. How should the router, which reads only what the agent writes, do the same?

## Decision

- **Text is gzipped as it is first sent, and kept.** A file whose type is text (HTML, CSS, JavaScript, JSON,
  SVG, WebAssembly and the like, never images, fonts or archives), between 1 KB and 16 MB, goes gzipped to a
  browser whose `Accept-Encoding` takes gzip, with `Vary: Accept-Encoding`. The copy is made once per file as it
  is on disk (its path, size and when it was written) on a blocking thread, and kept in memory, at most 64 MB of
  copies, the oldest let go first (`bins/router/src/gzip.rs`). A copy gzip makes no smaller is not used.
  (Changed 22 December 2026: such a file is remembered by its name, which now counts towards the 64 MB as a copy does,
  so it goes in its turn; it counted for nothing, and was remembered until the router stopped.)
- **Every file has a tag.** Its size and when it was written, per copy (`weft_domain::negotiation`), so making
  it reads nothing. An `If-None-Match` that names it is answered `304` with no body.
- **Revalidated on every visit**, as Vercel does by default: `Cache-Control: public, max-age=0,
  must-revalidate`. The deploy's own headers (`vercel.json`, or a build output's routes) are applied after and
  win.
- **Only the build's own files.** (Changed 21 December 2026.) Every folder files are served from (the output directory,
  the project's root directory, a build output's `static` and `functions`) is found from the checkout the agent made,
  and one that leads out of it, itself or by a link on the way, serves nothing: a repository, a build command or a
  running app can make any of them a link. It was judged by its own real place before, so an output directory that was a
  link to the agent's folder served the server's key. `BuildRoot` (`bins/router/src/build_root.rs`) is the only way to
  a build's file, and the Rust rule pack holds the router to it (`build-path-judged-apart`).
- **Sent as it is read.** (Changed 21 December 2026.) A file that is not gzipped goes to its visitor a piece of 64 KB
  at a time, as fast as they take it (`bins/router/src/file_body.rs`). It was read whole first, a
  copy in the router's memory for each visitor until they had taken it. A file being gzipped is held whole while its
  copy is made, one at a time for each processor, and every answer from a kept copy shares it. Whatever else the router
  reads whole of a build says how much of it it takes (`BuildRoot::read`).
- The dashboard's files at the control plane follow the same rules, with copies its build writes (decision
  0042).

## Why

- A build is written once and served many times, and the router serves many builds: compressing each file once
  and keeping the copy costs a few milliseconds per file per router start, and nothing per request after. A copy
  written beside each file by the agent would survive restarts, but would put files in the build a visitor could
  ask for by name, and every build made before would lack them.
- gzip, not Brotli: every browser takes it, and `flate2` was already in the dependency tree (the image crate's
  PNG). Brotli saves a further tenth on text and is the next step if measurements ask for it.
- A tag from size and time is what most servers use (nginx among them): reading a file to hash it on each
  request would cost what the `304` saves. The agent writes each build into a folder of its own, so a file only
  changes when a revision is built again on the same server, which writes it again.

## Consequences

- Measured on the e2e stack (docs/e2e.md flow 22): a 5 KB page went as 122 bytes, revalidated as a `304` of none;
  the gzipped path ran at p50 0.24 ms and 10,800 requests a second, the same as the file as it is.
- A router holds up to 64 MB more in memory once it has sent that much text; it used 11 MB in the run above.
