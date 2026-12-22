// A schedule said in words, every number of it, so that a slip in a field reads wrong at once.

import type { Schedule } from "./cron.ts";

const WEEKDAYS = ["Sunday", "Monday", "Tuesday", "Wednesday", "Thursday", "Friday", "Saturday"];
const MONTHS = [
  "January",
  "February",
  "March",
  "April",
  "May",
  "June",
  "July",
  "August",
  "September",
  "October",
  "November",
  "December",
];

const two = (value: number) => String(value).padStart(2, "0");

function listed(words: readonly string[]): string {
  return words.length < 2 ? (words[0] ?? "") : `${words.slice(0, -1).join(", ")} and ${words.at(-1)}`;
}

/** Three or more in a row are said as the first to the last. */
function spans(values: readonly number[], name: (value: number) => string): string {
  const rows: number[][] = [];
  for (const value of values) {
    const last = rows.at(-1);
    if (last && last.at(-1) === value - 1) last.push(value);
    else rows.push([value]);
  }
  return listed(
    rows.flatMap((row) => (row.length > 2 ? [`${name(row[0] ?? 0)} to ${name(row.at(-1) ?? 0)}`] : row.map(name))),
  );
}

function ordinal(day: number): string {
  const teen = day > 10 && day < 14;
  return `${day}${teen ? "th" : (["th", "st", "nd", "rd"][day % 10] ?? "th")}`;
}

/** The step a field takes from 0 to its end and round again evenly, or none. */
function step(values: readonly number[], size: number): number | undefined {
  const every = size / values.length;
  return Number.isInteger(every) && values.every((value, i) => value === i * every) ? every : undefined;
}

function times({ minute, hour }: Schedule): string {
  const minutes = minute.values;
  const hours = hour.values;
  const first = hours[0] ?? 0;
  const last = hours.at(-1) ?? 0;
  const everyMinute = step(minutes, 60);
  const [only, ...others] = minutes;
  const past = others.length === 0 ? two(only ?? 0) : undefined;
  if (hours.length === 24) {
    if (everyMinute === 1) return "Every minute";
    if (everyMinute === 60) return "Every hour, on the hour";
    if (everyMinute !== undefined) return `Every ${everyMinute} minutes`;
    return `Every hour, at ${spans(minutes, String)} ${only === 1 && past ? "minute" : "minutes"} past`;
  }
  if (hours.length * minutes.length <= 6) {
    return `At ${listed(hours.flatMap((h) => minutes.map((m) => `${two(h)}:${two(m)}`)))}`;
  }
  const inARow = last - first === hours.length - 1;
  const everyHour = step(hours, 24);
  if (past && inARow) return `Every hour from ${two(first)}:${past} to ${two(last)}:${past}`;
  if (past && everyHour !== undefined) return `Every ${everyHour} hours from 00:${past}`;
  const within = inARow ? `from ${two(first)}:00 to ${two(last)}:59` : `in the hours ${spans(hours, two)}`;
  if (everyMinute === 1) return `Every minute ${within}`;
  if (everyMinute !== undefined && !past) return `Every ${everyMinute} minutes ${within}`;
  return `At ${spans(minutes, String)} minutes past, ${within}`;
}

function days({ day, month, weekday }: Schedule): string {
  const months = month.values.length === 12 ? "" : spans(month.values, (value) => MONTHS[value - 1] ?? "");
  const names = spans(weekday.values, (value) => WEEKDAYS[value] ?? "");
  // A run of weekdays reads as itself, "Monday to Friday"; any other as "every Monday and Friday".
  const named = names.includes(" to ") && !names.includes(" and ") ? names : `every ${names}`;
  // Where both fields say something, a day that matches either one counts.
  const allDates = day.values.length === 31;
  const allNames = weekday.values.length === 7;
  if (day.any ? allNames : allDates || (allNames && !weekday.any)) {
    return months ? `every day in ${months}` : "every day";
  }
  if (day.any) return months ? `${named} in ${months}` : named;
  const dates = `on the ${spans(day.values, ordinal)} of ${months || "the month"}`;
  return weekday.any ? dates : `${dates}, and ${named}${months ? ` in ${months}` : ""}`;
}

/** `schedule` as a sentence. Its times are UTC, which the page says once of all of them. */
export function inWords(schedule: Schedule): string {
  const when = times(schedule);
  const on = days(schedule);
  return on === "every day" && schedule.hour.values.length === 24 ? `${when}.` : `${when}, ${on}.`;
}
