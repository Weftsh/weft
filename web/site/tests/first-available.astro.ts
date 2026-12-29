// `astro build --config tests/first-available.astro.ts`: the site from tests/first-available.ts, for the scenarios tagged
// @first-available. It has a config and a folder of its own, so nothing set wrong can put that catalog into `dist/`,
// which is what weft.sh serves.
import { readFileSync } from "node:fs";

import type { AstroUserConfig } from "astro";

import site from "../astro.config.mjs";
import type { MarketplaceCatalog } from "../src/data/marketplace";
import { firstAvailable } from "./first-available";

const CATALOG = "/src/data/marketplace-catalog.json";

export default {
  ...site,
  outDir: "./node_modules/.first-available",
  vite: {
    plugins: [
      {
        name: "first-available",
        enforce: "pre",
        load(id) {
          const file = id.split("?")[0] ?? id;
          if (!file.endsWith(CATALOG)) return null;
          return JSON.stringify(firstAvailable(JSON.parse(readFileSync(file, "utf8")) as MarketplaceCatalog));
        },
      },
    ],
  },
} satisfies AstroUserConfig;
