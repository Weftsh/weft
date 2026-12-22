// The cron page: a schedule read back in words with its next runs, the platform.json that has Weft keep it, and the
// line that checks an address. All of it in this page.

import { CronError, nextRuns, PRESETS, readCron } from "../tools/cron-healthcheck/cron.ts";
import { check, platformJson } from "../tools/cron-healthcheck/healthcheck.ts";
import { inWords } from "../tools/cron-healthcheck/words.ts";
import { keep, kept, made, part, sheets, worded } from "./tool-parts.ts";

const inUtc = new Intl.DateTimeFormat("en-GB", {
  weekday: "short",
  day: "numeric",
  month: "short",
  year: "numeric",
  hour: "2-digit",
  minute: "2-digit",
  timeZone: "UTC",
});
const here = new Intl.DateTimeFormat("en-GB", { weekday: "short", hour: "2-digit", minute: "2-digit" });

function start(root: HTMLElement): void {
  const preset = part<HTMLSelectElement>(root, "cron-preset");
  const expression = part<HTMLInputElement>(root, "cron-expression");
  const fields = [...root.querySelectorAll<HTMLInputElement>("[data-cron-field]")];
  const kind = part<HTMLSelectElement>(root, "cron-kind");
  const task = part<HTMLInputElement>(root, "cron-task");
  const url = part<HTMLInputElement>(root, "health-url");
  const status = part<HTMLInputElement>(root, "health-status");
  const seconds = part<HTMLInputElement>(root, "health-seconds");
  /** What was last written for each kind, so changing from one to the other and back loses nothing. */
  const tasks: Record<string, string> = { path: "/api/nightly", command: "node scripts/nightly.js" };

  /** An answer to copy, or the words for why there is none in its place. */
  const answer = (id: string, made: { text: string } | { refused: string }) => {
    const refused = "refused" in made;
    part(root, id).textContent = refused ? "" : made.text;
    part(root, `${id}-refused`).replaceChildren(...worded(refused ? made.refused : ""));
    part(root, `${id}-refused`).hidden = !refused;
    part(root, `${id}-part`).hidden = refused;
  };

  const show = () => {
    const words = part(root, "cron-words");
    const next = part(root, "cron-next");
    preset.value = PRESETS.some(([held]) => held === expression.value) ? expression.value : "";
    try {
      const schedule = readCron(expression.value);
      const runs = nextRuns(schedule, new Date(), 5);
      words.dataset.tone = "";
      words.textContent =
        runs.length > 0 ? inWords(schedule) : `${inWords(schedule)} No calendar has that day, so it never runs.`;
      next.replaceChildren(
        ...runs.map((run) => {
          const row = made("li", "", inUtc.format(run));
          if (run.getTimezoneOffset() !== 0) row.append(made("span", "", `${here.format(run)} where you are`));
          return row;
        }),
      );
      part(root, "cron-next-part").hidden = runs.length === 0;
      answer(
        "cron-file",
        platformJson({ kind: kind.value === "command" ? "command" : "path", text: task.value }, schedule.expression),
      );
    } catch (error) {
      if (!(error instanceof CronError)) throw error;
      words.dataset.tone = "error";
      words.replaceChildren(...worded(`Not a schedule Weft takes: ${error.message}.`));
      next.replaceChildren();
      part(root, "cron-next-part").hidden = true;
      answer("cron-file", { refused: "It needs a schedule first." });
    }
    for (const says of root.querySelectorAll<HTMLElement>("[data-cron-says]")) {
      says.hidden = says.dataset.cronSays !== kind.value;
    }
    answer("health-check", check(url.value, status.valueAsNumber, seconds.valueAsNumber));
  };

  /** The five fields as the expression has them. */
  const spread = () => {
    const parts = expression.value.trim().split(/\s+/);
    fields.forEach((field, i) => (field.value = parts[i] ?? ""));
  };
  const typed = () => {
    tasks[kind.value] = task.value;
    keep({ cron: expression.value.trim(), [kind.value]: task.value.trim(), url: url.value.trim() });
    show();
  };

  const address = kept();
  expression.value = address.get("cron") ?? expression.value;
  url.value = address.get("url") ?? url.value;
  for (const held of ["path", "command"]) {
    const text = address.get(held);
    if (text === null) continue;
    tasks[held] = text;
    kind.value = held;
  }
  task.value = tasks[kind.value] ?? "";

  preset.addEventListener("change", () => {
    if (!preset.value) return;
    expression.value = preset.value;
    spread();
    typed();
  });
  expression.addEventListener("input", () => {
    spread();
    typed();
  });
  for (const field of fields) {
    field.addEventListener("input", () => {
      expression.value = fields
        .map(({ value }) => value.replace(/\s+/g, ""))
        .join(" ")
        .trim();
      typed();
    });
  }
  kind.addEventListener("change", () => {
    task.value = tasks[kind.value] ?? "";
    typed();
  });
  for (const field of [task, url, status, seconds]) field.addEventListener("input", typed);
  sheets(root);
  spread();
  show();
}

const root = document.querySelector<HTMLElement>("[data-cron]");
if (root) start(root);
