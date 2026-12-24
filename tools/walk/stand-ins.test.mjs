// What the walk takes from the stand-ins it runs beside is there, and Stripe's says what Stripe would.
import assert from "node:assert/strict";
import { spawnSync } from "node:child_process";
import fs from "node:fs";
import os from "node:os";
import path from "node:path";
import { test } from "node:test";

import { invoices, paidInvoice, PROMOS } from "../e2e/stripe-invoices.mjs";

const folder = path.join(import.meta.dirname, "areas");
const areas = fs.readdirSync(folder).filter((file) => file.endsWith(".mjs")).map((file) => path.join(folder, file));

/** Links the modules named to it with all they import, and runs none: a name that is nowhere is said, as at a start. */
const LINK = `
  import fs from "node:fs";
  import path from "node:path";
  import vm from "node:vm";
  const known = new Map();
  const at = (file) => {
    if (!known.has(file)) known.set(file, new vm.SourceTextModule(fs.readFileSync(file, "utf8"), { identifier: file }));
    return known.get(file);
  };
  const find = async (name, from) => {
    if (name.startsWith(".")) return at(path.resolve(path.dirname(from.identifier), name));
    return new vm.SyntheticModule(Object.keys(await import(name)), () => {}, { identifier: name });
  };
  for (const file of process.argv.slice(1)) {
    const area = at(file);
    if (area.status === "unlinked") await area.link(find).catch((error) => { console.log(file + ": " + error.message); process.exitCode = 1; });
  }`;
const link = (...files) => {
  const ran = spawnSync("node", ["--no-warnings", "--experimental-vm-modules", "--input-type=module", "-e", LINK, "--", ...files], { encoding: "utf8" });
  return { code: ran.status, said: ran.stdout + ran.stderr };
};

test("every area finds all it imports, so that what moved out of a file is missed before a night's walk", () => {
  assert.ok(areas.includes(path.join(folder, "billing.mjs")), String(areas));
  assert.deepEqual(link(...areas), { code: 0, said: "" });
});

test("an area that imports the promotion codes from where they are not is told so by name", () => {
  const dir = fs.mkdtempSync(path.join(os.tmpdir(), "weft-stand-ins-"));
  fs.writeFileSync(path.join(dir, "stripe.mjs"), "const PROMOS = [];\n");
  fs.writeFileSync(path.join(dir, "billing.mjs"), 'import { PROMOS } from "./stripe.mjs";\nPROMOS.find(() => true);\n');
  const { code, said } = link(path.join(dir, "billing.mjs"));
  fs.rmSync(dir, { recursive: true, force: true });
  assert.equal(code, 1, said);
  assert.match(said, /does not provide an export named 'PROMOS'/);
});

// The codes moved to another file, and a walk was the first to see that this found nothing.
test("no area looks for what a stand-in has in its text: it imports it", () => {
  const reads = (text) => /readFileSync\([^)]*tools\/e2e\/[\w-]+\.mjs/.test(text);
  const once = 'const codeOf = (id) => new RegExp(`id: "${id}", code: "([^"]+)"`).exec(fs.readFileSync(`${TREE}/tools/e2e/stripe.mjs`, "utf8"))[1];';
  assert.ok(reads(once));
  assert.deepEqual(areas.filter((file) => reads(fs.readFileSync(file, "utf8"))), []);
});

test("Stripe's stand-in collects what a promotion code leaves of the first month, as Stripe does", () => {
  const collected = (servers, code) => {
    const subscription = { id: "sub_1", customer: "cus_1", metadata: {}, items: { data: [{ quantity: servers }] } };
    const paid = paidInvoice("in_1", 1, subscription, PROMOS.find((promo) => promo.code === code) ?? null);
    assert.equal(invoices[0], paid, "the invoice kept is the one that was sent");
    return paid.amount_paid;
  };
  const codes = [undefined, ...PROMOS.map((promo) => promo.code)];
  assert.deepEqual(codes.map((code) => [code, collected(1, code), collected(3, code)]), [
    [undefined, 500, 800],
    ["ADMINREMIX", 0, 0],
    ["FIRSTMONTH", 0, 0],
    ["EARLY25", 100, 160],
    ["TWOOFF", 300, 600],
  ]);
});
