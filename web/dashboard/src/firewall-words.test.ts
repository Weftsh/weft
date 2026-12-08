import assert from "node:assert/strict";
import { test } from "node:test";

import type { IpRule } from "@weft/sdk";

import { addresses, cloudflare, cloudflareNotInFront, perWindow, rateLimit } from "./firewall-words.ts";

const block = (range: string): IpRule => ({ range, action: "block" });
const allow = (range: string): IpRule => ({ range, action: "allow" });

test("with no rules every address is let in, and blocks are named while there are few", () => {
  assert.equal(addresses([]), "Every address is let in.");
  assert.equal(addresses([block("203.0.113.0/24")]), "Every address but 203.0.113.0/24.");
  assert.equal(
    addresses([block("203.0.113.7"), block("2001:db8::/32")]),
    "Every address but 203.0.113.7 and 2001:db8::/32.",
  );
  assert.equal(addresses([block("a"), block("b"), block("c")]), "Every address but 3 ranges.");
});

test("once a range is let in, only those are, less what is blocked", () => {
  assert.equal(addresses([allow("198.51.100.0/24")]), "Only 198.51.100.0/24.");
  assert.equal(
    addresses([block("198.51.100.66"), allow("198.51.100.0/24")]),
    "Only 198.51.100.0/24, less 198.51.100.66.",
  );
  assert.equal(addresses([allow("a"), allow("b"), allow("c"), block("d")]), "Only 3 ranges, less d.");
});

test("a rate limit reads per its window, in plain words for the usual ones", () => {
  assert.equal(perWindow({ requests: 100, per_seconds: 60 }), "100 requests a minute");
  assert.equal(perWindow({ requests: 1, per_seconds: 1 }), "1 request a second");
  assert.equal(perWindow({ requests: 1_000_000, per_seconds: 86_400 }), "1,000,000 requests a day");
  assert.equal(perWindow({ requests: 5, per_seconds: 90 }), "5 requests every 90 seconds");
  assert.equal(rateLimit({ requests: 100, per_seconds: 3600 }), "Each address may send 100 requests an hour.");
  assert.equal(rateLimit(undefined), "Off: an address may send as many requests as it likes.");
});

test("says whether Cloudflare is in front of the custom domains, and what is gone around while it is not", () => {
  assert.equal(
    cloudflare(true),
    "In front of its custom domains: they answer Cloudflare alone, and Cloudflare is believed about who each visitor is.",
  );
  assert.equal(cloudflare(false), "Off: its custom domains answer every address.");
  assert.match(cloudflareNotInFront("shop"), /^Cloudflare is not in front of shop yet: /);
});
