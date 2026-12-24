// What every answer of weft.sh tells a browser (specs/features/site/headers.feature): Caddy's to send in production
// (`.github/deploy/Caddyfile`), which serve.mjs reads them from.

import { get, type IncomingHttpHeaders } from "node:http";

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

Then(
  "every page and {string} are sent compressed, in less than half their size",
  async ({ baseURL }, nowhere: string) => {
    for (const path of [...PATHS, nowhere]) {
      const { headers, bytes } = await sentTo(new URL(path, baseURL), "gzip");
      const plain = await sentTo(new URL(path, baseURL), "identity");
      expect(headers["content-encoding"], path).toBe("gzip");
      expect(headers.vary, path).toBe("Accept-Encoding");
      expect(bytes, `${path}: bytes sent`).toBeLessThan(plain.bytes / 2);
      expect(plain.headers, path).not.toHaveProperty("content-encoding");
    }
  },
);

/** What is sent for `url` to a browser that reads `encoding`, in bytes as they come, which `fetch` would unpack. */
function sentTo(url: URL, encoding: string) {
  return new Promise<{ headers: IncomingHttpHeaders; bytes: number }>((done, failed) => {
    get(url, { headers: { "accept-encoding": encoding } }, (answer) => {
      let bytes = 0;
      answer.on("data", (piece: Buffer) => (bytes += piece.length));
      answer.on("end", () => done({ headers: answer.headers, bytes }));
    }).on("error", failed);
  });
}
