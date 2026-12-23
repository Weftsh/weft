#!/usr/bin/env node
// A Vercel stand-in for the dashboard's browser tests and the flows in docs/e2e.md: the three calls Weft makes to
// Vercel's REST API when importing a project (the project, its variables decrypted, its domains). Every token sees
// the same three projects, by name or id; a token that starts with `bad-` is refused, as Vercel refuses one it does not
// know, with 403. `storefront` is linked to `acme/shop` and has a bit of everything an import meets: a setting made
// in Vercel's dashboard, variables for production and previews, one kept sensitive, one for development only, a
// `.vercel.app` address, a custom domain and a domain for one branch. `long-names` has a variable whose name is wider
// than a phone. `loose` is linked to no repository. Never for
// production: point a control plane at it with
//   WEFT_VERCEL_API_URL=http://127.0.0.1:4703
// Usage: node tools/e2e/vercel.mjs [port]   (4703 by default; 0 picks one and prints it)

import http from "node:http";

const PROJECTS = [
  {
    id: "prj_storefront",
    name: "storefront",
    rootDirectory: null,
    buildCommand: "npm run build --if-present",
    link: { type: "github", org: "acme", repo: "shop" },
    envs: [
      {
        key: "GREETING",
        value: "from-vercel",
        target: ["production", "preview"],
        type: "encrypted",
      },
      { key: "API_SECRET", target: ["production"], type: "sensitive" },
      { key: "DEBUG", value: "1", target: ["development"], type: "plain" },
      { key: "VERCEL_URL", value: "", target: ["production"], type: "system" },
    ],
    domains: [
      { name: "storefront.vercel.app", gitBranch: null },
      { name: "www.storefront.example", gitBranch: null },
      { name: "staging.storefront.example", gitBranch: "staging" },
    ],
  },
  {
    id: "prj_longnames",
    name: "long-names",
    rootDirectory: null,
    link: { type: "github", org: "acme", repo: "shop" },
    envs: [
      {
        key: "NEXT_PUBLIC_THE_ADDRESS_OF_THE_STAGING_PAYMENT_GATEWAY_FOR_LOCAL_WORK",
        value: "1",
        target: ["development"],
        type: "plain",
      },
    ],
    domains: [],
  },
  {
    id: "prj_loose",
    name: "loose",
    rootDirectory: null,
    link: null,
    envs: [],
    domains: [],
  },
];

const send = (res, status, body) => {
  res.writeHead(status, { "content-type": "application/json" });
  res.end(JSON.stringify(body));
};
const refuse = (res, status, code, message) =>
  send(res, status, { error: { code, message } });

const server = http.createServer((req, res) => {
  const url = new URL(req.url, "http://stand-in");
  const token = (req.headers.authorization ?? "").replace(/^Bearer /, "");
  if (!token || token.startsWith("bad-"))
    return refuse(res, 403, "forbidden", "Not authorized");
  const call = url.pathname.match(
    /^\/v(9|10)\/projects\/([^/]+)(\/env|\/domains)?$/,
  );
  if (req.method !== "GET" || !call)
    return refuse(res, 404, "not_found", "Not found");
  const [, version, id, part] = call;
  const project = PROJECTS.find(
    (p) => p.id === decodeURIComponent(id) || p.name === decodeURIComponent(id),
  );
  if (!project) return refuse(res, 404, "not_found", "Project not found");
  const { envs, domains, ...shown } = project;
  if (!part && version === "9") return send(res, 200, shown);
  if (part === "/env" && version === "10") {
    // Vercel shows a sensitive variable's key, never its value, even when asked to decrypt.
    const decrypt = url.searchParams.get("decrypt") === "true";
    return send(res, 200, {
      envs: envs.map((e) => ({
        ...e,
        value: e.type === "sensitive" || !decrypt ? undefined : e.value,
      })),
    });
  }
  if (part === "/domains" && version === "9")
    return send(res, 200, { domains });
  return refuse(res, 404, "not_found", "Not found");
});

server.listen(Number(process.argv[2] ?? 4703), "127.0.0.1", () => {
  console.log(`Vercel stand-in on http://127.0.0.1:${server.address().port}`);
});
