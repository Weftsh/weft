// 5-field cron expression helpers: validation, human summary, next run times. Pure: no I/O.

export type CronFieldName = "minute" | "hour" | "dayOfMonth" | "month" | "dayOfWeek";

export interface CronFields {
  minute: string;
  hour: string;
  dayOfMonth: string;
  month: string;
  dayOfWeek: string;
}

export interface CronParseResult {
  ok: boolean;
  expression: string;
  fields?: CronFields;
  error?: string;
  summary?: string;
  next_runs?: string[];
}

const MONTHS = ["Jan", "Feb", "Mar", "Apr", "May", "Jun", "Jul", "Aug", "Sep", "Oct", "Nov", "Dec"];
const WEEKDAYS = ["Sun", "Mon", "Tue", "Wed", "Thu", "Fri", "Sat"];

const RANGES: Record<CronFieldName, { min: number; max: number; names?: string[] }> = {
  minute: { min: 0, max: 59 },
  hour: { min: 0, max: 23 },
  dayOfMonth: { min: 1, max: 31 },
  month: { min: 1, max: 12, names: MONTHS },
  dayOfWeek: { min: 0, max: 7, names: WEEKDAYS }, // 7 == Sunday
};

function expandField(raw: string, name: CronFieldName): number[] | string {
  const spec = RANGES[name];
  const token = raw.trim().toLowerCase();
  if (!token) return "empty field";

  const resolve = (part: string): number | string => {
    if (/^\d+$/.test(part)) return Number(part);
    if (spec.names) {
      const idx = spec.names.findIndex((n) => n.toLowerCase() === part);
      if (idx >= 0) return name === "month" ? idx + 1 : idx;
    }
    return `unknown value "${part}"`;
  };

  const out = new Set<number>();
  for (const piece of token.split(",")) {
    const [rangePart, stepPart] = piece.split("/");
    const step = stepPart !== undefined ? Number(stepPart) : 1;
    if (!Number.isInteger(step) || step < 1) return "step must be a positive integer";
    const range = rangePart!;
    let start = spec.min;
    let end = spec.max;
    if (range !== "*") {
      if (range.includes("-")) {
        const [a, b] = range.split("-");
        const left = resolve(a!);
        const right = resolve(b!);
        if (typeof left === "string") return left;
        if (typeof right === "string") return right;
        start = left;
        end = right;
      } else {
        const only = resolve(range);
        if (typeof only === "string") return only;
        start = only;
        end = only;
      }
    }
    if (start > end) return "range start must be ≤ end";
    for (let n = start; n <= end; n += step) {
      if (n < spec.min || n > spec.max) return `${name} out of range`;
      // day-of-week 7 → 0
      out.add(name === "dayOfWeek" && n === 7 ? 0 : n);
    }
  }
  return [...out].sort((a, b) => a - b);
}

function describeField(values: number[], name: CronFieldName, raw: string): string {
  if (raw.trim() === "*") {
    if (name === "minute") return "every minute";
    if (name === "hour") return "every hour";
    if (name === "dayOfMonth") return "every day of the month";
    if (name === "month") return "every month";
    return "every day of the week";
  }
  if (name === "month") return values.map((v) => MONTHS[v - 1]).join(", ");
  if (name === "dayOfWeek") return values.map((v) => WEEKDAYS[v]).join(", ");
  if (name === "minute") return `minute ${values.join(", ")}`;
  if (name === "hour") return `hour ${values.join(", ")}`;
  return `day ${values.join(", ")}`;
}

function summarize(fields: CronFields, expanded: Record<CronFieldName, number[]>): string {
  const { minute, hour, dayOfMonth, month, dayOfWeek } = fields;
  if (minute === "0" && hour === "*" && dayOfMonth === "*" && month === "*" && dayOfWeek === "*") {
    return "At minute 0 of every hour";
  }
  if (
    dayOfMonth === "*" &&
    month === "*" &&
    dayOfWeek === "*" &&
    hour !== "*" &&
    minute !== "*" &&
    !hour.includes(",") &&
    !hour.includes("-") &&
    !hour.includes("/") &&
    !minute.includes(",") &&
    !minute.includes("-") &&
    !minute.includes("/")
  ) {
    return `Every day at ${hour.padStart(2, "0")}:${minute.padStart(2, "0")} UTC`;
  }
  if (dayOfMonth === "*" && month === "*" && dayOfWeek !== "*" && hour !== "*" && minute !== "*") {
    const hh = hour.includes(",") || hour.includes("-") || hour.includes("/") ? hour : hour.padStart(2, "0");
    const mm = minute.includes(",") || minute.includes("-") || minute.includes("/") ? minute : minute.padStart(2, "0");
    return `At ${hh}:${mm} UTC on ${describeField(expanded.dayOfWeek, "dayOfWeek", dayOfWeek)}`;
  }
  const parts = [
    describeField(expanded.minute, "minute", minute),
    describeField(expanded.hour, "hour", hour),
    describeField(expanded.dayOfMonth, "dayOfMonth", dayOfMonth),
    describeField(expanded.month, "month", month),
    describeField(expanded.dayOfWeek, "dayOfWeek", dayOfWeek),
  ];
  return parts.join("; ");
}

function matches(date: Date, expanded: Record<CronFieldName, number[]>): boolean {
  const dow = date.getUTCDay();
  const dom = date.getUTCDate();
  const month = date.getUTCMonth() + 1;
  const hour = date.getUTCHours();
  const minute = date.getUTCMinutes();
  if (!expanded.minute.includes(minute)) return false;
  if (!expanded.hour.includes(hour)) return false;
  if (!expanded.month.includes(month)) return false;
  const domOk = expanded.dayOfMonth.includes(dom);
  const dowOk = expanded.dayOfWeek.includes(dow);
  // Standard cron: if both DOM and DOW are restricted, match either (OR).
  const domStar = expanded.dayOfMonth.length === 31;
  const dowStar = expanded.dayOfWeek.length === 7;
  if (domStar && dowStar) return true;
  if (domStar) return dowOk;
  if (dowStar) return domOk;
  return domOk || dowOk;
}

function nextRuns(expanded: Record<CronFieldName, number[]>, from: Date, count: number): string[] {
  const cursor = new Date(from.getTime());
  cursor.setUTCSeconds(0, 0);
  cursor.setUTCMinutes(cursor.getUTCMinutes() + 1);
  const out: string[] = [];
  // Cap search at ~2 years of minutes.
  for (let i = 0; i < 60 * 24 * 366 * 2 && out.length < count; i++) {
    if (matches(cursor, expanded)) {
      out.push(cursor.toISOString().replace(/\.000Z$/, "Z"));
    }
    cursor.setUTCMinutes(cursor.getUTCMinutes() + 1);
  }
  return out;
}

/** Parse a 5-field cron expression and describe it. */
export function parseCron(expression: string, now: Date = new Date()): CronParseResult {
  const trimmed = expression.trim().replace(/\s+/g, " ");
  const parts = trimmed.split(" ");
  if (parts.length !== 5) {
    return { ok: false, expression: trimmed, error: "Use five fields: minute hour day-of-month month day-of-week." };
  }
  const fields: CronFields = {
    minute: parts[0]!,
    hour: parts[1]!,
    dayOfMonth: parts[2]!,
    month: parts[3]!,
    dayOfWeek: parts[4]!,
  };
  const expanded = {} as Record<CronFieldName, number[]>;
  for (const name of Object.keys(fields) as CronFieldName[]) {
    const result = expandField(fields[name], name);
    if (typeof result === "string") {
      return { ok: false, expression: trimmed, fields, error: `${name}: ${result}` };
    }
    expanded[name] = result;
  }
  return {
    ok: true,
    expression: trimmed,
    fields,
    summary: summarize(fields, expanded),
    next_runs: nextRuns(expanded, now, 5),
  };
}

export function fieldsToExpression(fields: CronFields): string {
  return `${fields.minute} ${fields.hour} ${fields.dayOfMonth} ${fields.month} ${fields.dayOfWeek}`;
}

export const CRON_PRESETS: { id: string; label: string; expression: string }[] = [
  { id: "hourly", label: "Hourly", expression: "0 * * * *" },
  { id: "daily", label: "Daily at 03:00 UTC", expression: "0 3 * * *" },
  { id: "weekdays", label: "Weekdays at 09:00 UTC", expression: "0 9 * * 1-5" },
  { id: "weekly", label: "Weekly Sunday 04:00 UTC", expression: "0 4 * * 0" },
  { id: "every-15", label: "Every 15 minutes", expression: "*/15 * * * *" },
];
