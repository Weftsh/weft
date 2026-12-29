// What a walk makes up never reaches a recording: each kind of secret Weft makes, as it stands where it is shown, and
// each kind of id, time and hash, written as what it is; and what an app says itself, left alone.
import assert from "node:assert/strict";
import crypto from "node:crypto";
import test from "node:test";
import { normalise } from "./normalise.mjs";

const hex = (bytes) => crypto.randomBytes(bytes).toString("hex");
const base64 = (bytes) => crypto.randomBytes(bytes).toString("base64");
const base64url = (bytes) => crypto.randomBytes(bytes).toString("base64url");
const at = Date.now();
const pem = (kind) => `-----BEGIN ${kind}-----\n${base64(300).match(/.{1,64}/g).join("\n")}\n-----END ${kind}-----`;

/** Every secret Weft makes: what it is, the secret, and the line it is shown on. */
const SECRETS = [
  ["an API token", `wbt_${hex(32)}`, (s) => `  "token": "${s}",`],
  ["an API token on a header", `wbt_${hex(32)}`, (s) => `>   authorization: Bearer ${s}`],
  ["a bypass token", `wbt_${hex(32)}`, (s) => `> GET http://shop.example.test/?x-weft-protection-bypass=${s}&a=1`],
  ["an app's own key", `team_a.shop.production.${hex(32)}`, (s) => `WEFT_TOKEN=wak1.${s}`],
  ["a key made for an install", `team_a.srv_k3vq9x2m7d4ha8nf.${at}.${hex(32)}`, (s) => `  WEFT_AGENT_TOKEN='wse1.${s}'`],
  ["a server's own key", `team_a.srv_k3vq9x2m7d4ha8nf.${hex(32)}`, (s) => `Bearer wsa1.${s}`],
  ["an MCP client's id", base64url(120), (s) => `"client_id": "wmc1.${s}"`],
  ["a webhook's signing secret", base64(32), (s) => `  secret  whsec_${s}`],
  ["the CLI's word for one, in JSON", base64(24), (s) => `{"secret":"whsec_${s}","id":"whook_k3vq9x2m7d4ha8nf"}`],
  ["a session", hex(32), (s) => `<   set-cookie: weft_session=${s}; HttpOnly; SameSite=Lax; Path=/; Max-Age=2592000`],
  ["a session over HTTPS", hex(32), (s) => `<   set-cookie: __Host-weft_session=${s}; Secure; HttpOnly`],
  ["a preview's cookie", `ann.${at}.${base64url(64)}`, (s) => `cookie: weft_preview=${s}; weft_pending=${s}`],
  ["a share link's cookie", `${at}.${base64url(64)}`, (s) => `set-cookie: weft_share=${s}; Path=/`],
  ["a bypass cookie", base64url(64), (s) => `set-cookie: __Host-weft_bypass=${s}; Path=/`],
  ["what a browser asked before it went to GitHub, sealed", base64url(200), (s) => `<   set-cookie: weft_asked_asked_917sekf6jxqg3vxs=${s}; HttpOnly; Path=/v1/auth/github`],
  ["a screenshot's grant", base64url(64), (s) => `GET /?weft_smoke=1&grant=${s} HTTP/1.1`],
  ["a share link", base64url(32), (s) => `  https://b--shop-abcdefgh.preview.example.test/_weft/share?link=${s}`],
  ["the link in a mail", base64url(32), (s) => `Confirm: http://127.0.0.1:4700/v1/alerts/confirm?token=${s}`],
  ["an OAuth code", base64url(32), (s) => `http://127.0.0.1:9/callback?code=${s}&state=${s}`],
  ["an OAuth challenge", base64url(32), (s) => `/oauth/authorize?response_type=code&code_challenge=${s}&code_challenge_method=S256`],
  ["an OAuth challenge in the address a sign-in goes on to", base64url(32), (s) => `/v1/auth/github?next=%2Foauth%2Fauthorize%3Fclient_id%3Dwmc1.${s}%26code_challenge%3D${s}%26state%3D${s}`],
  ["the same, in an address within that one", base64url(32), (s) => `?next=%2Flogin%3Fnext%3D%252Foauth%253Fclient_id%253Dwmc1.${s}%2526code_challenge%253D${s}`],
  ["an OAuth challenge on the page that asks", base64url(32), (s) => `<input type="hidden" name="code_challenge" value="${s}"><input type="hidden" name="state" value="${s}">`],
  ["the token of a mail's link, on the page it opens", base64url(32), (s) => `<input type="hidden" name="token" value="${s}"><button type="submit">`],
  ["an OAuth challenge in an address a page holds", base64url(32), (s) => `name="next" value="/oauth/authorize?client_id=wmc1.${s}&amp;code_challenge=${s}&amp;state=${s}">`],
  ["an API token within another address", `wbt_${hex(32)}`, (s) => `?next=%2Fconnect%3Fkey%3D${s}%26a%3D1`],
  ["an OAuth verifier", base64url(32), (s) => `> grant_type=authorization_code&code_verifier=${s}&code=${s}`],
  ["a signed upload", hex(32), (s) => `http://127.0.0.1:5056/walk/a?X-Amz-Credential=key%2F20261222&X-Amz-Signature=${s}`],
  ["variables sealed for another machine", `U2FsdGVkX1${base64(90)}`, (s) => `  ${s}\n  = 0`],
  ["sealed variables folded into lines", `U2FsdGVkX1${base64(120).match(/.{1,64}/g).join("\n  ")}`, (s) => `  ${s}\n  = 0`],
  ["a value that proves a domain", hex(16), (s) => `  TXT  _weft.example.test  weft-verify=${s}`],
  ["GitHub's token", `gho_${hex(20)}`, (s) => `access_token=${s}`],
  ["GitHub's token for an installation", `ghs_${hex(20)}`, (s) => `x-access-token:${s}@github`],
  ["a signed word of who opened an app", `eyJ${base64url(30)}.${base64url(60)}.${base64url(64)}`, (s) => `x-weft-identity: ${s}`],
  ["a server's SSH key", base64(51), (s) => `ssh-ed25519 ${s} weft`],
  ["an SSH key's fingerprint", base64(32).replace(/=+$/, ""), (s) => `SHA256:${s}`],
  ["a private key", pem("PRIVATE KEY"), (s) => `key_pem:\n${s}\nend`],
  ["a certificate", pem("CERTIFICATE"), (s) => s],
  ["an RSA key", pem("RSA PRIVATE KEY"), (s) => s],
  ["a person's referral code", "k3vq9x2m7d", (s) => `https://weft.sh/r/${s} (your code: ${s})`],
];
for (const [what, secret, shown] of SECRETS) {
  test(`${what} is written as what it is`, () => {
    // Many times over: a secret's own letters may read as something else (a time, a commit) in one of a thousand.
    const kept = normalise(shown(secret));
    for (let i = 0; i + 12 <= secret.length; i += 4) {
      const part = secret.slice(i, i + 12);
      if (/^(team_a|srv_|shop|prod|key%2F)/.test(part) || /-----|PRIVATE|CERTIFICATE/.test(part)) continue;
      assert.ok(!kept.includes(part), `${kept} still holds ${part}`);
    }
  });
}
test("a thousand of each kind of secret leave none of themselves", () => {
  for (let i = 0; i < 1000; i += 1) {
    for (const [secret, kept] of [
      [`wbt_${hex(32)}`, "wbt_<token>"],
      [`whsec_${base64(32)}`, "whsec_<secret>"],
      [`'sha256-${base64(32)}'`, "'sha256:<hash>'"],
      [`weft_session=${hex(32)}; Path=/`, "weft_session=<value>; Path=/"],
      [`?link=${base64url(32)}`, "?link=<value>"],
      [`wse1.team_a.srv_a.${at}.${hex(32)}`, "wse1.<key>"],
    ]) assert.equal(normalise(secret), kept);
  }
});
test("an id or a commit is one whatever its letters: one of forty has no digit in it", () => {
  const letters = "abcdefghijklmnopqrstuvwxyz234567";
  for (let i = 0; i < 2000; i += 1) {
    assert.equal(normalise(`rev_${[...crypto.randomBytes(16)].map((b) => letters[b % 32]).join("")} `), "rev_<id> ");
    assert.equal(normalise(`from acme/shop@${hex(4).slice(0, 7)}, on main`), "from acme/shop@<commit>, on main");
  }
});
test("ids, times and hashes are written as what they are", () => {
  for (const [said, kept] of [
    ["rev_k3vq9x2m7d4ha8nf of prj_k3vq9x2m7d4ha8nf on srv_k3vq9x2m7d4ha8nf", "rev_<id> of prj_<id> on srv_<id>"],
    ["rev_devjz7wueub3i6zy is on srv_dev", "rev_<id> is on srv_dev"],
    ["http://127.0.0.1:4792/c/pay/cs_test_12", "http://127.0.0.1:<port>/c/pay/cs_test_<n>"],
    ["whook_k3vq9x2m7d4ha8nf sent msg_k3vq9x2m7d4ha8nf", "whook_<id> sent msg_<id>"],
    ["?next=%2Fprojects%2Fprj_k3vq9x2m7d4ha8nf%3Frev%3Drev_k3vq9x2m7d4ha8nf", "?next=%2Fprojects%2Fprj_<id>%3Frev%3Drev_<id>"],
    ["msg_deploy_failed_rev_k3vq9x2m7d4ha8nf", "msg_deploy_failed_rev_<id>"],
    ["msg_server_hygiene_alert_srv_k3vq9x2m7d4ha8nf_1797934913280", "msg_server_hygiene_alert_srv_<id>_<ms>"],
    ["at 2026-12-22T01:02:03.456Z, 3 minutes ago", "at <time>, <ago>"],
    ["pl-shop previews; 1 running, 2 idle; room for 14 more", "pl-shop previews; <3 running or idle>; room for 14 more"],
    ["pl-shop previews; 2 running, 1 idle; room for 14 more", "pl-shop previews; <3 running or idle>; room for 14 more"],
    ["hygiene; 1 running, 1 stopped for filling the disk; room", "hygiene; <1 running or idle>, 1 stopped for filling the disk; room"],
    ["Tue, 22 Dec 2026 01:02:03 GMT", "<time>"],
    ["built in 12.4s", "built in <n> s"],
    ["https://main--shop-k3vq9x2m.preview.weft.localhost/", "https://main--shop-<scope>.preview.weft.localhost/"],
    ["https://shop-2424508s.weft.localhost/", "https://shop-<scope>.weft.localhost/"],
    ["acme/shop@1a2b3c4", "acme/shop@<commit>"],
    ["127.0.0.1:41234 answered, 127.0.0.1:8080 did not", "127.0.0.1:<port> answered, 127.0.0.1:8080 did not"],
    ['"machine": "12", "ipv4": "203.0.113.12"', '"machine": "<n>", "ipv4": "203.0.113.<n>"'],
    ["Settled on the secret key a5d4e492: no change of it is under way.", "Settled on the secret key <key>: no change of it is under way."],
    ["Settled on the secret key 12345678: no", "Settled on the secret key <key>: no"],
    ['{"id":12,"event":"deploy.failed"}', '{"id":<n>,"event":"deploy.failed"}'],
    // An answer handed on inside another's text, as a tool of MCP's is.
    [String.raw`\"seq\": 421,`, String.raw`\"seq\": <n>,`],
    ['"id": 4,\n    "event": "server.offline"', '"id": <n>,\n    "event": "server.offline"'],
    ['"smoke": {"status": 200, "millis": 8}', '"smoke": {"status": 200, "millis": <n>}'],
    ["cookie: weft_session=<value>; weft_asked_asked_917sekf6jxqg3vxs=<value>", "cookie: weft_session=<value>; weft_asked_asked_<id>=<value>"],
    ["refresh: 0; url=/v1/auth/github/confirm?request=asked_qf7n7jcy0w3say9s", "refresh: 0; url=/v1/auth/github/confirm?request=asked_<id>"],
    ["up to date, audited 1 package in 800ms", "up to date, audited 1 package in <a while>"],
    ["added 12 packages, and audited 13 packages in 2s", "added 12 packages, and audited 13 packages in <a while>"],
    ["Max-Age=599; retry-after: 41", "Max-Age=<n>; retry-after: <n>"],
    ['server-timing: total;dur=61.5, db;dur=0.0;desc="0 statements"', 'server-timing: total;dur=<n>, db;dur=<n>;desc="0 statements"'],
    ['server-timing: total;dur=15.5, db;dur=3.2;desc="6 statements"', 'server-timing: total;dur=<n>, db;dur=<n>;desc="6 statements"'],
    // What is left of a token's life, asked just before or just after a second had gone.
    ['"expires_in": 7775999,', '"expires_in": <n>,'],
    ['{"expires_in":7776000}', '{"expires_in":<n>}'],
    // By who built on that server before, and by what Node released last.
    ["  Node 22.24.0, fetched from nodejs.org\n  npm", "  Node 22.<n>, <fetched or kept>\n  npm"],
    ["  Node 22.24.0, kept on this server\n  npm", "  Node 22.<n>, <fetched or kept>\n  npm"],
    [String.raw`"Node 20.18.1, kept on this server\npnpm 9.15.0, fetched from registry.npmjs.org\n"`, String.raw`"Node 20.<n>, <fetched or kept>\npnpm 9.15.0, <fetched or kept>\n"`],
    ["Ruby's system, docker.io/library/ruby:3.3.14-bookworm, pulled", "Ruby's system, docker.io/library/ruby:3.3.14-bookworm, <fetched or kept>"],
  ]) assert.equal(normalise(said), kept);
});
test("how full a disk is, is of the machine walked on, and what its floor keeps free is not", () => {
  for (const [said, kept] of [
    ['  "space_used_percent": 84,', '  "space_used_percent": <n>,'],
    ['{"space_used_percent":100,"files_used_percent":7}', '{"space_used_percent":<n>,"files_used_percent":<n>}'],
    ["Its disk is 43% full.", "Its disk is <n>% full."],
    ["0 security updates, disk 84% full", "0 security updates, disk <n>% full"],
    ["disk 85% full, 91% of the disk's inodes used", "disk <n>% full, <n>% of the disk's inodes used"],
  ]) assert.equal(normalise(said), kept);
  for (const said of ['"keeps_free_percent": 10', "only 9% of its space is free", "a queue 80% full"]) assert.equal(normalise(said), said);
});
test("what an app and its author say is left as it is", () => {
  for (const said of [
    "shop v1 GET /items/42?page=3 200", "error: no project `srv_browser`", "repo    acme/shop", "exit 7, 512 MB, 3 replicas",
    "x-vercel-cache: PRERENDER", "GREETING=hello", "content-type: text/html; charset=utf-8", "20 of 100 requests", "node:22-alpine",
    "what production's last build kept on this server", "Node 22.24.0 is what it asks for", "the lever, pulled twice",
    "3 running, 1 idle",
    // An app's own timing is what the app says.
    'server-timing: total;dur=61.5, render;dur=12.0', 'server-timing: db;dur=3.2;desc="6 statements"',
  ]) assert.equal(normalise(said), said);
});
