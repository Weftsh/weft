import assert from "node:assert/strict";
import { test } from "node:test";

import { providerName } from "./providers.ts";

test("names a provider as it names itself, and one it does not know as written", () => {
  assert.equal(providerName("digitalocean"), "DigitalOcean");
  assert.equal(providerName("linode"), "linode");
});
