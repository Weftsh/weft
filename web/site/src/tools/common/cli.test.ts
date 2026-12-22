import assert from "node:assert/strict";
import { readFileSync, writeFileSync } from "node:fs";
import { it } from "node:test";

import { convertCompose } from "../compose-to-weft/convert.ts";
import { COMPOSE_EXAMPLES } from "../compose-to-weft/examples.ts";
import { parseCompose } from "../compose-to-weft/parse.ts";
import { checkEnv, ENV_EXAMPLE } from "../env-linter/lint.ts";

/** One of each kind of service that gives a command the examples do not. */
const REST = `services:
  shop:
    build:
      context: ./apps/shop
      dockerfile: docker/prod.Dockerfile
    ports: ["8000:8000"]
  jobs:
    build: ./apps/jobs
    command: python jobs.py
  admin:
    build: ./apps/admin
    expose: [9999]
`;

/** In the CLI's own folder, whose tests parse each line of it (`site_tools_tests.rs`): so what these tools give a
 *  visitor changes only with that test run again, and so does what the CLI takes. */
const HELD = new URL("../../../../../bins/cli/src/site_tools.txt", import.meta.url);

it("gives the commands the CLI's own test parses", () => {
  const composed = [...Object.values(COMPOSE_EXAMPLES), REST].map(
    (text) => convertCompose(parseCompose(text), { repo: "acme/shop" }).commands,
  );
  const checked = checkEnv(ENV_EXAMPLE, "shop");
  assert.ok("commands" in checked);
  // The .env tool's read each value from the file and hand it to `weft` on standard input.
  const given = [...composed, checked.commands]
    .flatMap((paste) => paste.split(" &&\n"))
    .map((line) => line.slice(line.lastIndexOf("| ") + 1).trim());
  const all = `${[...new Set(given)].join("\n")}\n`;
  if (process.env["WEFT_WRITE"]) writeFileSync(HELD, all);
  assert.equal(readFileSync(HELD, "utf8"), all, "write it again: WEFT_WRITE=1, then run the CLI's tests");
});
