import assert from "node:assert/strict";
import { test } from "node:test";

import type { Domain, ImportReport } from "@weft/sdk";

import { afterOpen, switchClosing, switchSteps } from "./switch-words.ts";

const www: Domain = {
  domain: "www.storefront.com",
  url: "https://www.storefront.com",
  records: [{ type: "CNAME", name: "www", zone: "storefront.com", value: "storefront.weft.test" }],
  status: "elsewhere",
  status_detail: "Vercel (cname.vercel-dns.com)",
};

const report = (more: Partial<ImportReport>): ImportReport => ({
  project: {
    id: "prj_1",
    name: "storefront",
    repo: "acme/storefront",
    production_branch: "main",
    url: "https://storefront.weft.test",
    created_at: 1,
  },
  created: true,
  variables: ["DATABASE_URL"],
  domains: ["www.storefront.com"],
  not_carried_over: [],
  ...more,
});

test("walks each domain from where it points now, after deploying production first", () => {
  const apex: Domain = { domain: "storefront.com", url: "https://storefront.com", status: "waiting" };
  assert.deepEqual(switchSteps(report({ switch: [www, apex] })), [
    "Deploy production first, so it answers once DNS points here: `weft deploy storefront`",
    "www.storefront.com points at Vercel (cname.vercel-dns.com): make it `CNAME www storefront.weft.test` at the DNS provider for storefront.com.",
    "storefront.com has no record yet: make its record once storefront runs on a server (its Domains tab shows it then).",
  ]);
  assert.match(switchClosing(report({ switch: [www] })) ?? "", /^Weft takes each domain's certificate/);
});

test("says nothing more for a domain already live, and has no steps without domains", () => {
  const live = { ...www, status: "live" as const, status_detail: undefined };
  const running = report({ switch: [live], variables: [] });
  const project = { ...running.project, production: { id: "rev_1" } as never };
  assert.deepEqual(switchSteps({ ...running, project }), ["www.storefront.com points here already, and is live."]);
  assert.equal(switchClosing({ ...running, project }), undefined);
  assert.deepEqual(switchSteps(report({})), []);
});

test("a domain behind Cloudflare is made there, with the proxy off until it is live", () => {
  const proxied = { ...www, status: "cloudflare" as const, status_detail: undefined };
  const running = report({ switch: [proxied], variables: [] });
  const project = { ...running.project, production: { id: "rev_1" } as never };
  assert.deepEqual(switchSteps({ ...running, project }), [
    "www.storefront.com resolves to Cloudflare, which Weft cannot see past: make `CNAME www storefront.weft.test` at the DNS provider for storefront.com, with Cloudflare's proxy off until it is live.",
  ]);
});

// `weft deploy storefront` puts the production branch in the place of a folder's deploy or a promoted preview.
test("names no deploy command where production serves something already", () => {
  const project = { ...report({}).project, production: { id: "rev_1" } as never };
  assert.equal(
    switchSteps(report({ switch: [www], project }))[0],
    "Deploy again, so production has the variables imported.",
  );
  assert.equal(afterOpen(report({ project })), " and deploy production again, so it has the variables imported.");
  assert.equal(afterOpen(report({ project, variables: [] })), ".");
});

test("without a domain to switch, says how to deploy what production does not serve yet", () => {
  assert.equal(afterOpen(report({})), " to deploy it, or run `weft deploy storefront`.");
  assert.equal(afterOpen(report({ switch: [www] })), ".");
});
