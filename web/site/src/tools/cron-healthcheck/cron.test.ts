import assert from "node:assert/strict";
import { execFileSync } from "node:child_process";
import { readFileSync } from "node:fs";
import { describe, it } from "node:test";

import { CronError, LONGEST, nextRuns, PRESETS, readCron } from "./cron.ts";
import { check, platformJson } from "./healthcheck.ts";
import { inWords } from "./words.ts";

interface Answer {
  schedule: string;
  runs?: string[];
  refused?: string;
}

/** What the domain answers, which is what a deploy does with a schedule. Its own test writes the file
 *  (`crates/domain/src/cron_answers_tests.rs`): a case to hold both to is added there. */
const DOMAIN = JSON.parse(
  readFileSync(new URL("../../../../../crates/domain/src/cron_answers.json", import.meta.url), "utf8"),
) as { after: string; count: number; answers: Answer[] };

/** What the page answers, as the file has it. */
function answer(schedule: string, after = DOMAIN.after, count = DOMAIN.count): Answer {
  try {
    const runs = nextRuns(readCron(schedule), new Date(after), count);
    return { schedule, runs: runs.map((run) => run.toISOString().replace("T", " ").replace(":00.000Z", "")) };
  } catch (error) {
    assert.ok(error instanceof CronError);
    return { schedule, refused: error.message };
  }
}

describe("a schedule, as Weft reads one", () => {
  it("takes, refuses and runs what the domain does, in its words", () => {
    assert.ok(DOMAIN.answers.length > 300, `${DOMAIN.answers.length} schedules`);
    const short = DOMAIN.answers.filter(({ schedule }) => schedule.length <= LONGEST);
    assert.deepEqual(
      short.map(({ schedule }) => answer(schedule)),
      short,
    );
  });

  it("differs from the domain in one thing: it takes no schedule longer than a person would write", () => {
    const long = DOMAIN.answers.filter(({ schedule }) => schedule.length > LONGEST);
    assert.ok(long.some(({ runs }) => runs));
    for (const { schedule } of long) assert.equal(answer(schedule).refused, "it is longer than 200 characters");
    const paste = `${"1,".repeat(500_000)}1 * * * *`;
    assert.equal(answer(paste).refused, "it is longer than 200 characters");
    const everyMinute = Array.from({ length: 60 }, (_, i) => i).join();
    assert.equal(readCron(`${everyMinute} * * * *`).minute.values.length, 60);
  });

  it("looks past a century with no leap day, and says soon of a day no month has that it never comes", () => {
    assert.deepEqual(answer("0 0 29 2 *", "2096-03-01T00:00:00Z", 1).runs, ["2104-02-29 00:00"]);
    const from = process.cpuUsage();
    assert.deepEqual(answer("* * 31 2,4,6 *").runs, []);
    const { user, system } = process.cpuUsage(from);
    const worked = (user + system) / 1_000;
    assert.ok(worked < 500, `${worked} ms of work`);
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
