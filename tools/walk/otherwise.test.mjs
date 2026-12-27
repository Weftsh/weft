// What a run's page says of a walk and the last one of `main` before it, on made-up walks and a stand-in for GitHub: a
// difference is told and fails nothing, and what an app answered is text on the page, whatever it holds.
import assert from "node:assert/strict";
import { execFileSync, spawnSync } from "node:child_process";
import fs from "node:fs";
import os from "node:os";
import path from "node:path";
import { test } from "node:test";

const area = (...all) => `# An area\n${all.map(([name, said, how = "ok"]) => `\n== ${name}\n${said}\n-> ${how.padEnd(8)} ${name}\n`).join("")}`;
const [EARLIER, NOW] = ["a".repeat(40), "b".repeat(40)];
// `gh api <path> [--jq <filter>]`: the runs of heavy.yml on main, what the earlier one kept, and that as a zip.
const GH = `#!/usr/bin/env bash
set -euo pipefail
case "$2" in *"$DOWN"*) echo "gh: HTTP 502" >&2; exit 1 ;; esac
case "$2" in
  */heavy.yml/runs?*event=workflow_dispatch*) jq -nc --arg sha "$EARLIER" '[78, 77, 70 | {id: ., head_sha: $sha, created_at: (now | todate)}]' ;;
  */heavy.yml/runs?*) echo '[]' ;;
  */runs/70/artifacts?name=walk-answers*) cat "$HERE/kept.json" ;;
  */artifacts/700/zip) cat "$HERE/walk.zip" ;;
  *) echo "gh: nobody told this stand-in of $2" >&2; exit 1 ;;
esac
`;
const ZIP = "import os, sys, zipfile\nwith zipfile.ZipFile(sys.argv[2], 'w') as z:\n  for f in os.listdir(sys.argv[1]): z.write(os.path.join(sys.argv[1], f), f)";

/** The page of a walk that answered `now` after one of main that answered `before` (null: none was kept). */
function told({ before, now, commit = NOW, down = "nothing is down", zip }) {
  const at = fs.mkdtempSync(path.join(os.tmpdir(), "weft-otherwise-"));
  try {
    const write = (dir, areas) => { fs.mkdirSync(path.join(at, dir), { recursive: true }); for (const [name, text] of Object.entries(areas)) fs.writeFileSync(path.join(at, dir, `${name}.txt`), text); };
    write("walk", { steps: "ok  shop  it sells  1.0 s\n" });
    if (now) write("walk/norm", now);
    write("walk/raw", { shop: "a key the walk made up" });
    write("before", before ?? {});
    fs.writeFileSync(path.join(at, "kept.json"), JSON.stringify(before ? [{ id: 700, expired: false }] : []));
    if (zip === undefined) execFileSync("python3", ["-c", ZIP, path.join(at, "before"), path.join(at, "walk.zip")]);
    else fs.writeFileSync(path.join(at, "walk.zip"), zip);
    fs.writeFileSync(path.join(at, "gh"), GH, { mode: 0o755 });
    const env = { ...process.env, PATH: `${at}:${process.env.PATH}`, HERE: at, DOWN: down, EARLIER, GITHUB_REPOSITORY: "Weftsh/weft", GITHUB_SERVER_URL: "https://github.com", GITHUB_RUN_ID: "77", GITHUB_SHA: commit };
    delete env.WEFT_CI_REPO;
    const { status, stdout } = spawnSync("node", [path.join(import.meta.dirname, "otherwise.mjs"), path.join(at, "walk")], { encoding: "utf8", env });
    assert.equal(status, 0, "whatever it finds, the job is not red for it");
    assert.match(stdout, /^\n## Answers otherwise than the last walk of main\n\n/);
    assert.doesNotMatch(stdout, /a key the walk made up/);
    const whole = path.join(at, "walk/otherwise.txt");
    return { page: stdout, whole: fs.existsSync(whole) ? fs.readFileSync(whole, "utf8") : null };
  } finally {
    fs.rmSync(at, { recursive: true, force: true });
  }
}
/** What stands in the page's one block, without the indent that makes it one. */
const block = (page) => page.split("\n").filter((line) => line.startsWith("    ")).map((line) => line.slice(4));
const SHOP = { shop: area(["it sells", "HTTP 200"], ["it ships", "HTTP 200"]) };

test("a difference is told with its area, both commits and what lies between them", () => {
  const { page, whole } = told({ before: { ...SHOP, env: area(["it is set", "yes"]) }, now: { shop: area(["it sells", "HTTP 404"], ["it ships", "HTTP 200"]), env: area(["it is set", "yes"]) } });
  assert.ok(page.includes(`[the walk of \`${EARLIER.slice(0, 10)}\`](https://github.com/Weftsh/weft/actions/runs/70)`), page);
  assert.ok(page.includes(`\`${NOW.slice(0, 10)}\``) && page.includes(`(https://github.com/Weftsh/weft/compare/${EARLIER}...${NOW})`), page);
  assert.match(page, /\n1 of 2 areas answers? otherwise: shop\n/);
  assert.ok(block(page).includes("-HTTP 200") && block(page).includes("+HTTP 404"), page);
  assert.ok(whole.includes("\n-HTTP 200\n+HTTP 404\n"), whole);
  assert.doesNotMatch(page, /noise|env/);
});

test("no difference is one line, with how many steps were compared", () => {
  const { page, whole } = told({ before: SHOP, now: SHOP });
  assert.match(page, /\nNo difference: 2 steps of 1 area answer the same\.\n$/);
  assert.match(whole, /No difference: 2 steps/);
  assert.deepEqual(block(page), []);
});

test("a step one of the two machines could not run is no difference, and is not counted", () => {
  const { page, whole } = told({ before: { shop: area(["it sells", "HTTP 200"], ["it ships", "no kernel for it", "not-here"]) }, now: SHOP });
  assert.match(page, /\nNo difference: 1 step of 1 area answers the same\.\n/);
  assert.match(whole, /shop: not compared, since one of the two could not run it: it ships/);
});

test("an area only one of the two has is named as that", () => {
  const { page } = told({ before: { ...SHOP, gone: area(["it was", "x"]) }, now: { ...SHOP, fresh: area(["it is", "y"]) } });
  assert.match(page, /\nOnly in this walk: fresh\n/);
  assert.match(page, /\nOnly in the walk before: gone\n/);
  assert.match(page, /\nNo difference: 2 steps of 1 area/);
});

test("two walks of one commit differ by the walk's own noise", () => {
  const { page } = told({ before: SHOP, now: { shop: area(["it sells", "HTTP 404"]) }, commit: EARLIER });
  assert.match(page, /same commit[^\n]*the walk's own noise/);
  assert.doesNotMatch(page, /\/compare\//);
});

test("with nothing to compare, one line says which: no earlier walk, no walk now, or no word from GitHub", () => {
  const line = (of) => { const { page, whole } = told(of); assert.equal(whole, null); return page.split("\n").slice(3).join("\n"); };
  assert.match(line({ before: null, now: SHOP }), /^Nothing to compare with: no earlier run on main still has its `walk-answers`\.\n$/);
  assert.match(line({ before: SHOP, now: null }), /^No walk to compare: this one kept no answers\.\n$/);
  assert.match(line({ before: SHOP, now: {} }), /^No walk to compare/, "a walk that made its folders and then could not start");
  for (const down of ["/heavy.yml/", "name=walk-answers", "/zip"]) assert.match(line({ before: SHOP, now: SHOP, down }), /^Nothing was compared: GitHub did not answer[^\n]*\n$/, down);
  assert.match(line({ before: SHOP, now: SHOP, zip: "half a zip" }), /^Nothing was compared: [^\n]*could not be read[^\n]*\n$/);
});

test("after 200 lines it is cut off, and says how many are left and where they are", () => {
  const many = (word) => ({ shop: area(["it lists", Array.from({ length: 300 }, (_, i) => `${word} ${i}`).join("\n")]) });
  const { page, whole } = told({ before: many("old"), now: many("new") });
  assert.equal(block(page).length, 200);
  const all = whole.slice(whole.indexOf("=== shop answers otherwise"), whole.indexOf("\n\n1 of 1 area")).split("\n").length;
  assert.ok(all > 600, whole);
  assert.match(page, new RegExp(`\\n${all - 200} more lines are in \`otherwise\\.txt\`, in the artifact \`walk\`\\.\\n`));
  assert.ok(whole.includes("+new 299"), "the file has them all");
});

test("a line of 10,000 characters is cut on the page and whole in the file", () => {
  const { page, whole } = told({ before: SHOP, now: { shop: area(["it sells", "x".repeat(10_000)]) } });
  assert.ok(page.split("\n").every((line) => line.length < 550), "no line of the page is long");
  assert.match(page, /x … 9501 more characters\n/);
  assert.ok(whole.includes(`+${"x".repeat(10_000)}\n`));
});

test("an answer cannot end the block, become Markdown or be a command to the runner", () => {
  const said = "```\n::error::owned\n\n# owned\n</code></pre><b>owned</b>\none\r::error::owned\r\n## owned\u001b[31m\0";
  const { page } = told({ before: SHOP, now: { shop: area(["it sells", said]) } });
  // Markdown ends a line at a lone carriage return too, and what follows it would stand outside the block.
  for (const line of page.split(/\r\n|\n|\r/)) if (/owned|```/.test(line)) assert.match(line, /^ {4}/, line);
  assert.doesNotMatch(page, /[\0\r\u001b]/);
  assert.match(page, /\n\n {4}=== shop answers otherwise\n/, "a block of its own begins after an empty line");
});
