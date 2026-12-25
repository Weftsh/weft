// What the answers' shape is called: a digest of the files in `web/sdk/src` that say it, `types.ts` and every
// `*-types.ts`. What a browser keeps carries it (decision 0263), and is not drawn by a dashboard built from others, so a
// deploy that changes none of them empties no browser.

import { createHash } from "node:crypto";
import { readdirSync, readFileSync } from "node:fs";
import { join } from "node:path";

/** The digest of the files in `folder` that say the shape. */
export function shapeOf(folder) {
  const files = readdirSync(folder).filter((name) => /^(.+-)?types\.ts$/.test(name));
  if (!files.includes("types.ts")) throw new Error(`${folder} has no types.ts, which says the shape of the answers`);
  const digest = createHash("sha256");
  for (const name of files.sort())
    digest
      .update(`${name}\0`)
      .update(readFileSync(join(folder, name)))
      .update("\0");
  return digest.digest("hex").slice(0, 16);
}
