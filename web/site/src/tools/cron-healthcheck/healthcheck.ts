// The two things people mean by "check my app on a schedule": a cron, which Weft runs and whose answer it only writes
// down, and a check, whose answer something has to act on. Each is given as what it is.

import { shellQuote } from "../common/commands.ts";

/** What a cron does at its time: a path of the app called with GET, or a command run in a copy of production's build. */
export interface Task {
  kind: "path" | "command";
  text: string;
}

/** The `platform.json` that runs `task` on `schedule`, or why there is none. */
export function platformJson(task: Task, schedule: string): { text: string } | { refused: string } {
  const text = task.text.trim();
  if (!text) return { refused: task.kind === "path" ? "Give it a path to call." : "Give it a command to run." };
  if (task.kind === "path" && !text.startsWith("/")) return { refused: "A path starts with `/`." };
  const cron = `{ "${task.kind}": ${JSON.stringify(text)}, "schedule": ${JSON.stringify(schedule)} }`;
  return { text: `{\n  "$schema": "https://weft.sh/schema/platform.json",\n  "crons": [${cron}]\n}` };
}

/** One line for a script or another machine's own cron: it prints `up` and ends with 0, or prints `down` and does not. */
export function check(url: string, status: number, seconds: number): { text: string } | { refused: string } {
  const address = URL.canParse(url.trim()) ? new URL(url.trim()) : undefined;
  if (!address || !/^https?:$/.test(address.protocol))
    return { refused: "Give it an address that starts with https://." };
  const expected = Number.isInteger(status) && status >= 100 && status <= 599 ? status : 200;
  const most = Number.isInteger(seconds) && seconds >= 1 && seconds <= 120 ? seconds : 5;
  const asks = `curl -s -o /dev/null -w '%{http_code}' --max-time ${most} ${shellQuote(address.href)}`;
  return { text: `if [ "$(${asks})" = ${expected} ]; then echo up; else echo down; false; fi` };
}
