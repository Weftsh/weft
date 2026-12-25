import assert from "node:assert/strict";
import { execFileSync } from "node:child_process";
import { describe, it } from "node:test";

import { CronError, LONGEST, nextRuns, PRESETS, readCron } from "./cron.ts";
import { check, platformJson } from "./healthcheck.ts";
import { inWords } from "./words.ts";

/** A Tuesday. */
const NOW = new Date("2026-12-22T14:30:20Z");
const runs = (expression: string, count = 3, from = NOW) =>
  nextRuns(readCron(expression), from, count).map((run) => run.toISOString().slice(0, 16).replace("T", " "));

function refused(expression: string): string {
  try {
    readCron(expression);
  } catch (error) {
    assert.ok(error instanceof CronError);
    return error.message;
  }
  return "";
}

describe("a schedule, as Weft reads one", () => {
  it("runs at the minutes its steps, ranges and lists name", () => {
    assert.deepEqual(runs("0 3 * * *"), ["2026-12-23 03:00", "2026-12-24 03:00", "2026-12-25 03:00"]);
    assert.deepEqual(runs("*/15 * * * *"), ["2026-12-22 14:45", "2026-12-22 15:00", "2026-12-22 15:15"]);
    assert.deepEqual(runs("0 9-17/4 * * 1-5"), ["2026-12-22 17:00", "2026-12-23 09:00", "2026-12-23 13:00"]);
    assert.deepEqual(runs("5/20 14 * * *", 2), ["2026-12-22 14:45", "2026-12-23 14:05"], "from 5 to the end by 20");
    assert.deepEqual(runs("31 14 * * *", 1), ["2026-12-22 14:31"], "a run later in this hour counts");
    assert.deepEqual(runs("30 14 * * *", 1), ["2026-12-23 14:30"], "one twenty seconds ago does not");
  });

  it("counts Sunday as 0 or 7", () => {
    assert.deepEqual(runs("0 0 * * 0", 1), ["2026-12-27 00:00"]);
    assert.deepEqual(runs("0 0 * * 7", 1), ["2026-12-27 00:00"]);
    assert.deepEqual(runs("0 0 * * 5-7", 3), ["2026-12-25 00:00", "2026-12-26 00:00", "2026-12-27 00:00"]);
  });

  it("runs on a day that matches either field where both name one", () => {
    // The 24th, or any Friday, which is the 25th.
    assert.deepEqual(runs("0 0 24 * 5"), ["2026-12-24 00:00", "2026-12-25 00:00", "2027-01-01 00:00"]);
    // `1-31` names every date, and is not `*`: every day matches, whatever its name.
    assert.deepEqual(runs("0 0 1-31 * 5"), ["2026-12-23 00:00", "2026-12-24 00:00", "2026-12-25 00:00"]);
  });

  it("finds a leap day, across a century that has none, and says of a day no month has that it never comes", () => {
    assert.deepEqual(runs("0 12 29 2 *", 2), ["2028-02-29 12:00", "2032-02-29 12:00"]);
    assert.deepEqual(runs("0 0 29 2 *", 1, new Date("2096-03-01T00:00:00Z")), ["2104-02-29 00:00"]);
    const from = process.cpuUsage();
    assert.deepEqual(runs("* * 31 2,4,6 *"), []);
    const { user, system } = process.cpuUsage(from);
    const worked = (user + system) / 1_000;
    assert.ok(worked < 500, `${worked} ms of work`);
  });

  it("refuses what Weft refuses, in its words", () => {
    // The cases of `refuses_what_vercel_refuses` in crates/domain/src/cron_tests.rs, and what a paste may hold.
    for (const bad of [
      "* * * *",
      "* * * * * *",
      "61 * * * *",
      "* 24 * * *",
      "0 0 0 * *",
      "0 0 * 13 *",
      "0 0 * * MON",
      "0 0 * JAN *",
      "0 0 L * *",
      "*/0 * * * *",
      "5-1 * * * *",
      "0 0 ? * *",
      "",
      "1,,2 * * * *",
      "1-2-3 * * * *",
      "-1 * * * *",
      "1e1 * * * *",
      "0x5 * * * *",
      `${"1,".repeat(500_000)}1 * * * *`,
    ]) {
      assert.ok(refused(bad), bad.slice(0, 40));
    }
    assert.equal(refused("0 0 * *"), "it has 4 fields, and a schedule has five");
    assert.equal(
      refused("0 0 * * MON"),
      "day of week: `MON` is not a number (names such as MON or JAN are not supported)",
    );
    assert.equal(refused("0 25 * * *"), "hour: `25` is outside 0-23");
    assert.equal(refused("*/0 * * * *"), "minute: a step of 0 never moves");
    assert.equal(readCron(`${Array.from({ length: 60 }, (_, i) => i).join()} * * * *`).minute.values.length, 60);
    assert.ok(LONGEST < 1_000);
  });

  it("takes a step past the field's end for one run", () => {
    assert.deepEqual(readCron("7/4294967295 * * * *").minute.values, [7]);
  });
});

describe("a schedule in words", () => {
  it("says every number a schedule holds", () => {
    const said: [string, string][] = [
      ["0 3 * * *", "At 03:00, every day."],
      ["*/15 * * * *", "Every 15 minutes."],
      ["0 * * * *", "Every hour, on the hour."],
      ["1 * * * *", "Every hour, at 1 minute past."],
      ["*/25 * * * *", "Every hour, at 0, 25 and 50 minutes past."],
      ["0 9 * * 1-5", "At 09:00, Monday to Friday."],
      ["30 6,18 1,15 * *", "At 06:30 and 18:30, on the 1st and 15th of the month."],
      ["*/20 9-17 * * 2,4", "Every 20 minutes from 09:00 to 17:59, every Tuesday and Thursday."],
      ["5 */2 * * *", "Every 2 hours from 00:05, every day."],
      ["0 0-12 * * *", "Every hour from 00:00 to 12:00, every day."],
      ["*/5 2,4 * * *", "Every 5 minutes in the hours 02 and 04, every day."],
      ["0 0 13 * 5", "At 00:00, on the 13th of the month, and every Friday."],
      ["0 0 1-31 * 5", "At 00:00, every day."],
      ["0 12 29 2 *", "At 12:00, on the 29th of February."],
      ["0 0 22,23,3 6-8 *", "At 00:00, on the 3rd, 22nd and 23rd of June to August."],
      ["* * * 1 *", "Every minute, every day in January."],
    ];
    for (const [expression, words] of said) assert.equal(inWords(readCron(expression)), words, expression);
    for (const [expression] of PRESETS) assert.ok(inWords(readCron(expression)), expression);
  });
});

describe("what keeps the schedule, and what checks the app", () => {
  it("writes a platform.json that holds the path or the command as it was typed", () => {
    const made = platformJson({ kind: "command", text: ' node a.js "x\\y" ' }, "0 3 * * *");
    assert.ok("text" in made);
    assert.deepEqual(JSON.parse(made.text), {
      $schema: "https://weft.sh/schema/platform.json",
      crons: [{ command: 'node a.js "x\\y"', schedule: "0 3 * * *" }],
    });
    assert.ok("text" in platformJson({ kind: "path", text: "/api/nightly" }, "0 3 * * *"));
    assert.ok("refused" in platformJson({ kind: "path", text: "api/nightly" }, "0 3 * * *"));
    assert.ok("refused" in platformJson({ kind: "command", text: " " }, "0 3 * * *"));
  });

  /** The check run by a shell whose `curl` answers `status` and writes down what it was asked. */
  function run(line: string, status: string): { said: string; failed: boolean } {
    const script = `curl() { printf '%s\\n' "$@" >&2; printf ${status}; }\n${line}\n`;
    try {
      return { said: execFileSync("bash", ["-c", script], { encoding: "utf8", stdio: "pipe" }), failed: false };
    } catch (error) {
      return { said: String((error as { stdout: string }).stdout), failed: true };
    }
  }

  it("prints up for the status it was given, and prints down and fails for any other", () => {
    const made = check("https://shop.example.com/health?a=1&b=2", 204, 3);
    assert.ok("text" in made);
    assert.match(made.text, /--max-time 3 'https:\/\/shop\.example\.com\/health\?a=1&b=2'/);
    assert.deepEqual(run(made.text, "204"), { said: "up\n", failed: false });
    assert.deepEqual(run(made.text, "200"), { said: "down\n", failed: true });
    assert.deepEqual(run(made.text, "000"), { said: "down\n", failed: true });
  });

  it("takes no address but a web one, and lets none out of its quotes", () => {
    for (const bad of ["", "shop.example.com", "file:///etc/hosts", "javascript:0"]) {
      assert.ok("refused" in check(bad, 200, 5), bad);
    }
    const made = check("https://shop.example.com/$(echo owned)';echo owned;'", 200, 5);
    assert.ok("text" in made);
    assert.deepEqual(run(made.text, "200"), { said: "up\n", failed: false });
  });
});
