import assert from "node:assert/strict";
import { test } from "node:test";

import { makeCommand, reaches, stops, wrongDays, wrongName } from "./token-words.ts";

const NOW = 1_800_000_000_000;
const DAY = 86_400_000;

test("says what a token reaches as the CLI does", () => {
  assert.equal(reaches({ id: "t", created_at: 0, project: "shop" }), "previews of shop");
  assert.equal(reaches({ id: "t", created_at: 0, project: "shop", reach: "previews" }), "previews of shop");
  assert.equal(reaches({ id: "t", created_at: 0, project: "shop", reach: "production" }), "shop, production included");
  assert.equal(reaches({ id: "t", created_at: 0 }), "everything its person may do");
  assert.equal(reaches({ id: "t", created_at: 0, client: "Claude", access: "full" }), "everything its person may do");
});

test("says what a client that only reads may read, as the CLI does", () => {
  const read = (reads?: readonly string[]) =>
    reaches({ id: "t", created_at: 0, client: "Claude", access: "read", reads });
  assert.equal(read(), "every project, to read alone");
  assert.equal(read(["shop"]), "shop, to read alone");
  assert.equal(read(["blog", "shop"]), "blog and shop, to read alone");
  assert.equal(read(["a", "b", "c", "d", "e"]), "a, b, c and 2 more, to read alone");
  assert.equal(read([]), "no project any more, to read alone");
});

test("says how long a token lasts, counting part of a day as a day", () => {
  assert.equal(stops({ id: "t", created_at: 0, expires_at: NOW + 7 * DAY }, NOW), "for 7 more days");
  assert.equal(stops({ id: "t", created_at: 0, expires_at: NOW + 6 * DAY + 1 }, NOW), "for 7 more days");
  assert.equal(stops({ id: "t", created_at: 0, expires_at: NOW + 1 }, NOW), "for 1 more day");
  assert.equal(stops({ id: "t", created_at: 0, expires_at: NOW }, NOW), "stopped");
  assert.equal(stops({ id: "t", created_at: 0 }, NOW), "while its person is a member");
});

test("writes the command that makes a token, saying only what is not the default", () => {
  const asked = { name: "claude", project: "shop", days: "30", production: false };
  assert.equal(makeCommand(asked), "weft tokens create --name claude --project shop");
  assert.equal(makeCommand({ ...asked, days: "" }), "weft tokens create --name claude --project shop");
  assert.equal(makeCommand({ ...asked, days: "7" }), "weft tokens create --name claude --project shop --days 7");
  assert.equal(
    makeCommand({ ...asked, days: "007", production: true }),
    "weft tokens create --name claude --project shop --reach production --days 7",
  );
  assert.equal(makeCommand({ ...asked, name: " claude " }), "weft tokens create --name claude --project shop");
  // The CLI reads what follows a bare `--name` as a flag when it starts with a dash.
  assert.equal(makeCommand({ ...asked, name: "-x" }), "weft tokens create --name=-x --project shop");
});

test("writes no command until there is a name and a project the API would take", () => {
  const asked = { name: "claude", project: "shop", days: "30", production: false };
  for (const wrong of [{ name: "" }, { name: " " }, { project: "" }, { name: "x; rm -rf ~" }, { days: "400" }])
    assert.equal(makeCommand({ ...asked, ...wrong }), undefined, JSON.stringify(wrong));
});

test("refuses the names and days the API refuses, and no others", () => {
  // The names `check_token_name`'s own test holds it to.
  for (const name of ["claude", "ci-release.2", "a_b", "x".repeat(40), ""]) assert.equal(wrongName(name), undefined);
  for (const name of ["two words", "a/b", "é", "$(id)", "x".repeat(41)])
    assert.match(wrongName(name) ?? "", /is not a token name: 1 to 40 letters, digits/, name);
  for (const days of ["", "1", "30", "365"]) assert.equal(wrongDays(days), undefined, days);
  for (const days of ["0", "366", "400"]) assert.equal(wrongDays(days), `a token works for 1 to 365 days, not ${days}`);
  for (const days of ["-1", "7.5", "a week"]) assert.equal(wrongDays(days), `“${days}” is not a number of days`);
});
