// A static export (decision 0042): the control plane serves `out/` from WEFT_DASHBOARD_DIR, so the dashboard
// needs no server of its own. Pages are folders (`/project/`), and which project or tab is in the query string.
import { fileURLToPath } from "node:url";

import { shapeOf } from "./scripts/shape.mjs";

/** @type {import("next").NextConfig} */
export default {
  output: "export",
  trailingSlash: true,
  images: { unoptimized: true },
  transpilePackages: ["@weft/ui", "@weft/sdk"],
  poweredByHeader: false,
  // What a browser keeps of the answers says which shape they are of (`src/kept.ts`). The `PUBLIC_*` are
  // product analytics' (issue 2573), baked in as the site's are: a project key is meant to be public, and a
  // build without one sends nothing anywhere.
  env: {
    WEFT_SHAPE: shapeOf(fileURLToPath(new URL("../sdk/src", import.meta.url))),
    PUBLIC_POSTHOG_KEY: process.env.PUBLIC_POSTHOG_KEY ?? "",
    PUBLIC_POSTHOG_HOST: process.env.PUBLIC_POSTHOG_HOST ?? "https://us.i.posthog.com",
    PUBLIC_RELEASE: process.env.PUBLIC_RELEASE ?? "development",
  },
  devIndicators: false,
  // Its types are checked once, by `tsc` over the whole tsconfig after the build (`pnpm run typecheck`, which the
  // dashboard's gate runs): Next's own pass checked the same files less the tests, 8.5 s more of every CI run. The
  // build still writes the route types in .next/types that the check reads.
  typescript: { ignoreBuildErrors: true },
};
