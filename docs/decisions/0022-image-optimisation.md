# 0022: Images optimised at the router

Date: 2026-12-02. Status: accepted.

## Question

The PRD's Vercel parity: "images | Honored by the image optimizer", and image optimisation as an on-demand
resize, cached. Until now `vercel.json`'s `images` was read and warned about ("not offered yet"). What does
Weft answer, and where?

## Decision

- **The router answers `/_vercel/image?url=<path>&w=<width>&q=<quality>`**, as Vercel does, for a deployment
  whose `vercel.json` has `images`. `url` is a path in the deployment; `w` must be one of its `sizes`
  (Vercel's defaults when it lists none: 640, 750, 828, 1080, 1200, 1920, 2048, 3840); `q` is 1 to 100, 75
  unless given. Anything else is a 400 that says what is allowed.
- **Shrunk, never grown**, proportions kept, and sent as WebP to a browser whose `Accept` takes it when the
  deployment allows WebP (it does unless `formats` leaves it out), in the image's own format otherwise. SVG,
  GIF and anything else it does not read go out as they are. Answers carry `Vary: Accept` and the
  deployment's `minimumCacheTTL` (60 seconds unless given).
- **Behind the `ImageOptimizer` port**, with an adapter over the image crate (PNG, JPEG, WebP; WebP written
  lossless, as the crate writes it). It refuses images over 100 megapixels, so a crafted file cannot take the
  server's memory. The rules (widths, quality, format) are pure, in `weft_domain::images`.
- **An image is its build's to give.** (Changed 21 December 2026.) A deployment's own image is asked for of the
  build's routes, as the visitor would ask for it at its own path, with their headers: its redirects, its statuses and
  its middleware come first, and only a file they lead to is made smaller. The route read the file itself before. What the build
  refuses is refused here with the same status (404 where it redirects); an image middleware let a visitor have is
  answered `private`, for their browser alone to keep; the app is never asked for one; and a file that is no image (a
  JSON file, a page) is a 400, where it went out as it was.
- **Each result is kept** under `<data>/image-cache/<project>/<revision>/`, so it is made once per revision;
  a new deploy starts a new cache. Next.js apps keep using their own `/_next/image`, which their server runs.
- **The work and what it leaves are bounded.** (Changed 21 December 2026.) A visitor picks the image, the width and
  the quality, and each choice was another image decoded at once and another file kept for good. Now as many are made
  at once as half the server's processors, four at most, and one at a time above 25 megapixels; the originals of
  remote images are fetched eight at a time. An image waits ten seconds for its turn, and then the deployment's own
  goes as large as it is, and a remote one gets a 503 with `Retry-After`. An image is named by its file and its
  length, not by how its path was written, and by the quality only when it is not sent as WebP, which is written
  lossless; one request makes it and the others who ask for it meanwhile are given what it kept. The images and the
  originals of every app on a server take a gigabyte and 20,000 files together, the oldest let go first
  (`bins/router/src/kept_images.rs`); an original over 20 MB goes as it is.

## What this leaves for later

- Remote images (`domains`, `remotePatterns`): done in decision 0026.
- AVIF, and lossy WebP.
- The cache in the customer's bucket (the PRD's `image-cache/`), taken by a server that takes the app: done in
  decision 0106. On the server it is held to a size (above), and what was kept for a revision no longer routed goes when
  the disk runs short (Changed 22 December 2026, decision 0185); in the bucket, decision 0106's bounds hold it.
