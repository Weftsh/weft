// A cron schedule read as Weft reads one (`crates/domain/src/cron.rs`): five fields in UTC, with `*`, lists, ranges and
// steps, and nothing else. What the control plane would refuse is refused here in its words, so a schedule this page
// takes is one a deploy takes: `cron.test.ts` holds it to what the domain answers for some hundreds of them.

/** One field: the values that match, and whether it is `*`, which says nothing of the day. */
interface Field {
  values: number[];
  any: boolean;
}

export interface Schedule {
  expression: string;
  minute: Field;
  hour: Field;
  day: Field;
  month: Field;
  weekday: Field;
}

export const FIELDS = [
  ["minute", 0, 59],
  ["hour", 0, 23],
  ["day of month", 1, 31],
  ["month", 1, 12],
  ["day of week", 0, 7],
] as const;

/** Longer than any schedule: a list of every minute is 169 characters. */
export const LONGEST = 200;

/** The largest number the control plane reads, which holds one in 32 bits. */
const LARGEST = 2 ** 32 - 1;

/** Says why it is no schedule, for the visitor. */
export class CronError extends Error {}

function number(text: string): number {
  if (!/^\d+$/.test(text)) {
    throw new CronError(`\`${text}\` is not a number (names such as MON or JAN are not supported)`);
  }
  if (Number(text) > LARGEST) throw new CronError(`\`${text}\` is too large`);
  return Number(text);
}

/** `text` at the first `mark`, or whole. */
function cut(text: string, mark: string): [string, string | undefined] {
  const at = text.indexOf(mark);
  return at < 0 ? [text, undefined] : [text.slice(0, at), text.slice(at + 1)];
}

function field(text: string, low: number, high: number): Field {
  const values = new Set<number>();
  let any = false;
  for (const part of text.split(",")) {
    const [range, every] = cut(part, "/");
    const step = every === undefined ? 1 : number(every);
    if (step === 0) throw new CronError("a step of 0 never moves");
    const [first, last] = cut(range, "-");
    let from = low;
    let to = high;
    if (range === "*") any ||= step === 1;
    else {
      from = number(first);
      // `5/15` means from 5 to the end, every 15.
      if (last !== undefined) to = number(last);
      else if (every === undefined) to = from;
    }
    if (from < low || to > high || from > to) throw new CronError(`\`${part}\` is outside ${low}-${high}`);
    for (let value = from; value <= to; value += step) values.add(value);
  }
  return { values: [...values].sort((a, b) => a - b), any };
}

export function readCron(text: string): Schedule {
  const parts = text
    .slice(0, LONGEST + 1)
    // Not `\s`, which counts a byte order mark as white space, and U+0085 as none.
    .split(/\p{White_Space}+/u)
    .filter(Boolean);
  if (text.length > LONGEST) throw new CronError(`it is longer than ${LONGEST} characters`);
  if (parts.length !== FIELDS.length) {
    throw new CronError(`it has ${parts.length} ${parts.length === 1 ? "field" : "fields"}, and a schedule has five`);
  }
  const read = FIELDS.map(([name, low, high], i) => {
    try {
      return field(parts[i] ?? "", low, high);
    } catch (error) {
      if (!(error instanceof CronError)) throw error;
      throw new CronError(`${name}: ${error.message}`);
    }
  });
  const [minute, hour, day, month, weekday] = read as [Field, Field, Field, Field, Field];
  // Sunday is 0, and 7 too.
  weekday.values = [...new Set(weekday.values.map((value) => value % 7))].sort((a, b) => a - b);
  return { expression: parts.join(" "), minute, hour, day, month, weekday };
}

/** As standard cron has it: where both day fields say something, a day that matches either one matches. */
function onDay({ day, month, weekday }: Schedule, date: Date): boolean {
  if (!month.values.includes(date.getUTCMonth() + 1)) return false;
  const byDate = day.values.includes(date.getUTCDate());
  const byName = weekday.values.includes(date.getUTCDay());
  if (day.any) return weekday.any || byName;
  return weekday.any ? byDate : byDate || byName;
}

/** Days looked through for a run: past the eight years that can stand between two 29ths of February (1896 to 1904,
 *  2096 to 2104). */
const FURTHEST = 366 * 9;

/** The next `count` runs after `from`, or fewer where the schedule names days no calendar has. */
export function nextRuns(schedule: Schedule, from: Date, count: number): Date[] {
  const runs: Date[] = [];
  const midnight = Date.UTC(from.getUTCFullYear(), from.getUTCMonth(), from.getUTCDate());
  for (let ahead = 0; ahead < FURTHEST; ahead += 1) {
    const day = midnight + ahead * 86_400_000;
    if (!onDay(schedule, new Date(day))) continue;
    for (const hour of schedule.hour.values) {
      for (const minute of schedule.minute.values) {
        const at = day + (hour * 60 + minute) * 60_000;
        if (at > from.getTime()) runs.push(new Date(at));
        if (runs.length === count) return runs;
      }
    }
  }
  return runs;
}

export const PRESETS: readonly (readonly [string, string])[] = [
  ["0 3 * * *", "Every night"],
  ["*/15 * * * *", "Every 15 minutes"],
  ["0 * * * *", "Every hour"],
  ["0 9 * * 1-5", "Each weekday morning"],
  ["0 4 * * 0", "Every Sunday"],
  ["0 0 1 * *", "The first of each month"],
];
