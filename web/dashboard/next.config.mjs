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
  // What a browser keeps of the answers says which shape they are of (`src/kept.ts`).
  env: { WEFT_SHAPE: shapeOf(fileURLToPath(new URL("../sdk/src", import.meta.url))) },
  devIndicators: false,
  // Its types are checked once, by `tsc` over the whole tsconfig after the build (`pnpm run typecheck`, which the
  // dashboard's gate runs): Next's own pass checked the same files less the tests, 8.5 s more of every CI run. The
  // build still writes the route types in .next/types that the check reads.
  typescript: { ignoreBuildErrors: true },
};
