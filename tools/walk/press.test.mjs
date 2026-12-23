// What is written down of a page's buttons is the same from one walk to the next, though the ids of what it lists, and so
// its order, and the clock are not.
import assert from "node:assert/strict";
import os from "node:os";
import path from "node:path";
import test from "node:test";

process.env.WALK_OUT ??= path.join(os.tmpdir(), "walk-press");
process.env.WEFT_E2E ??= path.join(os.tmpdir(), "walk-press-e2e");
const { named, timeless, told } = await import("./press.mjs");
const { normalise } = await import("./normalise.mjs");
const button = (name, said, nth = 1) => ({ button: { name, nth, reachable: true }, said: [said] });
const [LOW, HIGH] = ["2b4y8vtjqq568r2e", "x1yepgqjvp1yy5d9"];

test("tokens listed in the order of their ids read the same from one run to the next, each with its own dialog", () => {
  const revoke = (id, name) => button(`Revoke tok_${id}`, `opens a dialog: Revoke ${name}? Whatever uses tok_${id} is refused`);
  const list = (...rows) => [button("New token", "shows: Name"), ...rows, button("Feedback", "opens a dialog")];
  const [one, other] = [list(revoke(LOW, "agent"), revoke(HIGH, "(weft login)")), list(revoke(LOW, "(weft login)"), revoke(HIGH, "agent"))];
  assert.equal(normalise(told(one, one).join("\n")), normalise(told(other, other).join("\n")));
  assert.notEqual(named(one[1].button), named(one[2].button), "a token's button is not another token's");
});
test("where on the page a button stood is not what orders its row", () => {
  const revoke = (id, name, at) => ({ button: { at, name: `Revoke tok_${id}`, nth: 1, reachable: true }, said: [`opens a dialog: Revoke ${name}?`] });
  const [one, other] = [[revoke(LOW, "agent", 1), revoke(HIGH, "laptop", 2)], [revoke(LOW, "laptop", 1), revoke(HIGH, "agent", 2)]];
  assert.equal(normalise(told(one, one).join("\n")), normalise(told(other, other).join("\n")));
});
test("a server's buttons stay together and in their order, and the page's others where they were", () => {
  const server = (id, step) => [button(`Server srv_${id} ${step} Details`, "shows: Hide"), button(`Diagnose srv_${id}`, `downloads ${step}`)];
  const page = (...rows) => [button("Add a server", "shows: Which kind"), ...rows.flat(), button("On", "sends PUT")];
  const [one, other] = [page(server(HIGH, "Step 2 of 4"), server(LOW, "Online")), page(server(HIGH, "Online"), server(LOW, "Step 2 of 4"))];
  const said = normalise(told(one, one).join("\n"));
  assert.equal(said, normalise(told(other, other).join("\n")));
  assert.deepEqual(said.match(/(?<=^ {2}").*(?=")/gm), ["Add a server", "Server srv_<id> Online Details", "Diagnose srv_<id>", "Server srv_<id> Step 2 of 4 Details", "Diagnose srv_<id>", "On"]);
  assert.match(said, /downloads Online[^]*downloads Step 2 of 4/);
});
test("a button does the same by keyboard though a clock went on meanwhile, and otherwise when it does", () => {
  const by = (said) => [button("Details", said)];
  assert.ok(told(by("shows: made 5s ago"), by("shows: made 7s ago")).includes("    and the same by keyboard"));
  assert.ok(told(by("shows: made 5s ago"), by("shows: nothing")).includes("    by keyboard shows: nothing"));
});
test("a table's minutes read the same, however many the visitors came in", () => {
  assert.equal(timeless("05:41\t2\t0\t0\t3 ms\t32 B\t12 ms\t72 MB"), "<a minute's figures>");
  assert.equal(timeless("05:42\t5\t1\t0\t11 ms\t1.2 KB\t0 ms\t70.5 MB"), "<a minute's figures>");
  assert.equal(timeless("Time\tRequests\t4xx"), "Time Requests 4xx");
  assert.equal(timeless("05:41 Built in 12 s"), "<clock> Built in 12 s".replace("12 s", timeless("12 s")));
});
