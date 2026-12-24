// What every answer of weft.sh tells a browser (specs/features/site/headers.feature): Caddy's to send in production
// (`.github/deploy/Caddyfile`), which serve.mjs reads them from.

import { expect } from "@playwright/test";
import type { DataTable } from "playwright-bdd";

import { PATHS, Then } from "./common";

Then(
  "every page and {string} are sent with these headers, once each:",
  async ({ request }, nowhere: string, table: DataTable) => {
    const wanted = table.raw().map(([name = "", value = ""]) => ({ name, values: [value] }));
    for (const path of [...PATHS, nowhere]) {
      const sent = (await request.get(path)).headersArray();
      const named = (name: string) => sent.filter((h) => h.name.toLowerCase() === name.toLowerCase());
      expect(
        wanted.map(({ name }) => ({ name, values: named(name).map((h) => h.value) })),
        path,
      ).toEqual(wanted);
    }
  },
);
