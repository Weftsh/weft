import assert from "node:assert/strict";
import { test } from "node:test";

import { standing, turnedOn } from "./edge-words.ts";

const edge = { cloud: "hetzner", address: "95.217.0.53", holder: "srv_1", standby: "srv_2", since: 1 };

test("says where every app answers and who holds the address, as `weft edge` does, its address and servers as code", () => {
  assert.equal(standing(edge), "Every app answers at `95.217.0.53`, held by `srv_1`, with `srv_2` standing by.");
  assert.equal(
    standing({ ...edge, standby: undefined }),
    "Every app answers at `95.217.0.53`, held by `srv_1`, with nothing standing by.",
  );
  assert.match(
    standing({ ...edge, holder: undefined, standby: undefined }),
    /held by no server: none in hetzner can hold it now, so each app answers at its own server's address until one can\.$/,
  );
  assert.equal(
    turnedOn(edge),
    "Weft's names point at `95.217.0.53` now: point each custom domain's A record there too.",
  );
});

test("says when the address goes back once edge mode is off, and what it gives while it is", () => {
  assert.match(
    standing({ ...edge, ending: 2, given_back_at: Date.UTC(2026, 11, 6, 12, 0) }),
    /is given back to hetzner at Dec 6, 2026/,
  );
  assert.match(standing({ ...edge, ending: 2 }), /given back to hetzner once a pass looks/);
  assert.match(
    standing(undefined),
    /^Each app answers at its own server's address\. Edge mode gives every app one address/,
  );
});
