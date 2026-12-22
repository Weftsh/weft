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
- **Each result is kept** under `<data>/image-cache/<project>/<revision>/`, so it is made once per revision;
  a new deploy starts a new cache. Next.js apps keep using their own `/_next/image`, which their server runs.

## What this leaves for later

- Remote images (`domains`, `remotePatterns`): done in decision 0026.
- AVIF, and lossy WebP.
- The cache in the customer's bucket (the PRD's `image-cache/`), taken by a server that takes the app: done in
  decision 0106. Pruning it there is not; on the server, what was kept for a revision no longer routed goes when the disk
  runs short (Changed 22 December 2026, decision 0185).
