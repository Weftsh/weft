import assert from "node:assert/strict";
import { test } from "node:test";

import { edgeBadge, standing, turnedOff, turnedOn } from "./edge-words.ts";

const edge = { cloud: "hetzner", address: "95.217.0.53", holder: "srv_1", standby: "srv_2", since: 1 };

test("says where every app answers and clearly distinguishes HA standby vs single-server mode", () => {
  assert.equal(
    standing(edge),
    "Every app answers at `95.217.0.53`, held by `srv_1`, with `srv_2` standing by for automatic failover.",
  );
  assert.deepEqual(edgeBadge(edge), { label: "HA standby active", tone: "good" });
  assert.equal(
    standing({ ...edge, standby: undefined }),
    "Every app answers at `95.217.0.53`, held by `srv_1` in single-server mode (no standby yet — automatic failover activates when a second online production server is added).",
  );
  assert.deepEqual(edgeBadge({ ...edge, standby: undefined }), {
    label: "Single-server (no standby)",
    tone: "busy",
  });
  assert.match(
    standing({ ...edge, holder: undefined, standby: undefined }),
    /held by no server: none in hetzner can hold it now, so each app answers at its own server's address until one can\.$/,
  );
  assert.deepEqual(edgeBadge({ ...edge, holder: undefined, standby: undefined }), {
    label: "No server available",
    tone: "bad",
  });
  assert.equal(
    turnedOn(edge),
    "The names Weft publishes move to `95.217.0.53` within a minute or two: point each custom domain's A record there too.",
  );
});

test("says when the address goes back once edge mode is off, and what it gives while it is", () => {
  assert.match(
    standing({ ...edge, ending: 2, given_back_at: Date.UTC(2026, 11, 6, 12, 0) }),
    /is given back to hetzner at Dec 6, 2026/,
  );
  assert.deepEqual(edgeBadge({ ...edge, ending: 2 }), { label: "Turning off", tone: "neutral" });
  assert.match(
    standing({ ...edge, ending: 2 }),
    /given back to hetzner two minutes after the last of Weft's names has left it\.$/,
  );
  assert.equal(edgeBadge(undefined), undefined);
  assert.match(
    standing(undefined),
    /^Each app answers at its own server's address\. Edge mode gives every app one permanent address/,
  );
});

test("says which custom domains to point elsewhere before another customer has the address", () => {
  const domain = { domain: "shop.example", url: "https://shop.example" };
  const record = { type: "A" as const, name: "@", zone: "shop.example", value: "203.0.113.1" };
  assert.equal(turnedOff(edge), undefined);
  assert.equal(
    turnedOff({
      ...edge,
      repoint: [
        { ...domain, records: [record] },
        { ...domain, domain: "new.example" },
      ],
    }),
    "hetzner gives `95.217.0.53` to another customer then. If it is the A record of a custom domain, change that now. Point `shop.example` at `203.0.113.1`. Point `new.example` at the server its production runs on, whose agent has not said its address yet.",
  );
});
