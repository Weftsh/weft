import assert from "node:assert/strict";
import { test } from "node:test";

import type { Domain } from "@weft/sdk";

import { added, noDomainWhilePrivate, standing, waiting, where } from "./domain-words.ts";

const cname: Domain = {
  domain: "www.shop.example",
  url: "https://www.shop.example",
  records: [{ type: "CNAME", name: "www", zone: "shop.example", value: "shop.weft.sh" }],
};

test("adding a domain says where its record goes, as the CLI does", () => {
  assert.equal(
    added("shop", cname),
    "Added www.shop.example. Make the record below at the DNS provider for shop.example: production answers on www.shop.example once it resolves.",
  );
  assert.equal(where(cname), "Make this record at the DNS provider for shop.example");
});

test("a domain with nothing to point at yet says when it will have a record", () => {
  const apex: Domain = { domain: "shop.example", url: "https://shop.example" };
  assert.equal(
    added("shop", apex),
    "Added shop.example. shop runs on no server yet, so there is no address to point shop.example at: its row says which record to make once it does.",
  );
  assert.equal(waiting("shop"), "Once shop runs on a server, this says which DNS record to make.");
});

test("a domain says where it stands as a visitor finds it, in the CLI's words", () => {
  assert.deepEqual(standing({ ...cname, status: "elsewhere", status_detail: "Vercel (cname.vercel-dns.com)" }), {
    badge: "Points elsewhere",
    tone: "busy",
    said: "It points at Vercel (cname.vercel-dns.com): change it to the record shown.",
  });
  assert.deepEqual(standing({ ...cname, status: "live" }), { badge: "Live", tone: "good" });
  assert.equal(
    standing({ ...cname, status: "certificate", status_detail: "nothing answered HTTPS at 95.217.0.10" })?.said,
    "It points at production; its certificate is not served yet (nothing answered HTTPS at 95.217.0.10).",
  );
  assert.equal(standing(cname), undefined, "a control plane that does not check says nothing of it");
});

test("a domain through Cloudflare says so, and what production's certificate needs, in the CLI's words", () => {
  assert.deepEqual(standing({ ...cname, status: "cloudflare" }), {
    badge: "Through Cloudflare",
    tone: "good",
    said: "Through Cloudflare: it resolves to Cloudflare, which Weft cannot see past, and production serves a valid certificate for it, as Cloudflare's Full (strict) mode needs.",
  });
  assert.deepEqual(
    standing({ ...cname, status: "cloudflare", status_detail: "nothing answered HTTPS at 95.217.0.10" }),
    {
      badge: "Through Cloudflare",
      tone: "busy",
      said: "Through Cloudflare: it resolves to Cloudflare, which Weft cannot see past, and production serves no certificate for it yet (nothing answered HTTPS at 95.217.0.10): Cloudflare's Full (strict) mode needs one, so turn the proxy off until it is live.",
    },
  );
});

test("a private project says why it can have no domain, and how to give it one", () => {
  assert.equal(
    noDomainWhilePrivate("inner"),
    "inner is private: it has no public address, so it can have no domain. The projects in its networks reach it at `http://inner.internal`. To give it a domain, make it public first: `weft access private inner off`.",
  );
});
