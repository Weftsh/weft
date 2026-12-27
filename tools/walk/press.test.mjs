// What is written down of a page's buttons is the same from one walk to the next, though the ids of what it lists, and so
// its order, and the clock are not.
import assert from "node:assert/strict";
import fs from "node:fs";
import os from "node:os";
import path from "node:path";
import test, { after } from "node:test";

// A folder of this run alone, as `browser.test.mjs` has: one with a name may be another user's.
const out = fs.mkdtempSync(path.join(os.tmpdir(), "walk-press-"));
after(() => fs.rmSync(out, { recursive: true, force: true }));
Object.assign(process.env, { WALK_OUT: path.join(out, "walk"), WEFT_E2E: path.join(out, "e2e") });
const { buttons, caught, named, pressed, timeless, told } = await import("./press.mjs");
const { close, person } = await import("./browser.mjs");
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
test("a button whose name has no id is of the server's row it stands in, and one that stands in none, or in a row of no id, stays where it was", async () => {
  const row = (id, ...names) => `<li aria-label="srv_${id}">${names.map((name) => `<button>${name.replace("srv_", `srv_${id}`)}</button>`).join("")}</li>`;
  const [placed, installing] = [["Change what srv_ takes", "Diagnose srv_"], ["Install runtime Step 2 of 4 7m 54s Details", "Diagnose srv_"]];
  const page = await person();
  const read = async (...rows) => {
    await page.setContent(`<button>Add a server</button><ul>${rows.join("")}</ul><ul><li aria-label="Zebra"><button>Zebra</button></li><li><button>Apple</button></li></ul>`);
    const all = (await buttons(page)).map((b) => ({ button: b, said: ["shows: Hide"] }));
    return normalise(told(all, all).join("\n"));
  };
  try {
    const said = await read(row(LOW, ...installing), row(HIGH, ...placed));
    assert.equal(said, await read(row(LOW, ...placed), row(HIGH, ...installing)));
    assert.deepEqual(said.match(/(?<=^ {2}").*(?=")/gm), ["Add a server", "Change what srv_<id> takes", "Diagnose srv_<id>", "Install runtime Step 2 of 4 <a while> Details", "Diagnose srv_<id>", "Zebra", "Apple"]);
  } finally {
    await close();
  }
});
test("two rows that each have a button of one name number it in the order they are written down in, whichever id came first", () => {
  const row = (id, does, nth) => [button(`${does} srv_${id}`, "shows: Hide"), { button: { name: "Details", nth, reachable: true, row: `srv_${id}` }, said: [`shows: to ${does}`] }];
  const page = (first, second) => [button("Details", "shows: the page's own"), ...row(LOW, first, 2), ...row(HIGH, second, 3)];
  const [one, other] = [page("Diagnose", "Remove"), page("Remove", "Diagnose")];
  const said = normalise(told(one, one).join("\n"));
  assert.equal(said, normalise(told(other, other).join("\n")));
  assert.deepEqual(said.match(/^ {2}".*/gm).map((line) => line.trim()), ['"Details"', '"Diagnose srv_<id>"', '"Details" (2)', '"Remove srv_<id>"', '"Details" (3)']);
  // By keyboard it is still the same button that is looked up, not the one that has the number written down.
  assert.ok(!said.includes("by keyboard shows"), said);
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
test("what a button opened is pressed before the button itself, which has another name now and folds it away", async () => {
  const html = `<!doctype html><button id="change" aria-label="Change what it takes">Change</button><main></main><script>
    const [change, main] = [document.querySelector("#change"), document.querySelector("main")];
    change.onclick = () => {
      const open = !main.innerHTML;
      change.setAttribute("aria-label", open ? "Done changing what it takes" : "Change what it takes");
      main.innerHTML = open ? '<button id="save">Save what it takes</button>' : "";
      if (open) main.querySelector("#save").onclick = () => fetch("/v1/labels", { method: "PUT", body: "{}" }).catch(() => {});
    };
  </script>`;
  const page = await person();
  try {
    const writes = await caught(page);
    await page.route("http://127.0.0.1:4700/servers", (route) => route.fulfill({ contentType: "text/html", body: html }));
    await page.goto("http://127.0.0.1:4700/servers");
    const said = await pressed(page, writes, "/servers", { name: "Change what it takes", nth: 1 }, "mouse");
    const inIt = said.filter((line) => line.startsWith("  in it"));
    assert.deepEqual(inIt, ['  in it, "Save what it takes" sends PUT /v1/labels {}', '  in it, "Done changing what it takes" sends nothing'], said.join("\n"));
  } finally {
    await close();
  }
});
test("a button is pressed once the dialog of the one before it has closed, however long it takes to", async () => {
  // As the dashboard's: the dialog goes a moment after Escape, and until then a click outside it only dismisses it.
  const html = `<!doctype html><button id="open">Manage tokens</button><main></main><script>
    const main = document.querySelector("main");
    document.querySelector("#open").onclick = () => {
      main.innerHTML = '<div></div><button id="revoke">Revoke one</button><button id="make">Make a token</button><button>Feedback</button>';
      const place = main.querySelector("div");
      main.querySelector("#revoke").onclick = () => (place.innerHTML = '<div role="alertdialog">Revoke one? <button>Cancel</button><button>Revoke</button></div>');
      main.querySelector("#make").onclick = () => fetch("/v1/tokens", { method: "POST", body: "{}" }).catch(() => {});
    };
    addEventListener("click", (e) => main.querySelector("[role]") && !e.target.closest("[role]") && e.stopPropagation(), true);
    addEventListener("keydown", (e) => e.key === "Escape" && setTimeout(() => (main.querySelector("div").innerHTML = ""), 130));
  </script>`;
  const page = await person();
  try {
    const writes = await caught(page);
    await page.route("http://127.0.0.1:4700/tokens", (route) => route.fulfill({ contentType: "text/html", body: html }));
    await page.goto("http://127.0.0.1:4700/tokens");
    const said = await pressed(page, writes, "/tokens", { name: "Manage tokens", nth: 1 }, "mouse");
    assert.ok(said.includes('  in it, "Make a token" sends POST /v1/tokens {}'), said.join("\n"));
  } finally {
    await close();
  }
});
