/** What a `Server-Timing` header says took how long: `db;dur=140.2, total;dur=151` is `{ db: 140.2, total: 151 }`. */
export function durations(header) {
  const took = {};
  // A description may hold a comma or a semicolon, between its quotes.
  for (const metric of (header ?? "").match(/(?:"(?:\\.|[^"\\])*"|[^,"])+/g) ?? []) {
    const [name, ...parts] = metric.replace(/"(?:\\.|[^"\\])*"/g, "").split(";");
    const dur = parts.map((part) => /^\s*dur\s*=\s*([\d.]+)\s*$/i.exec(part)?.[1]).find(Boolean);
    if (name.trim() && dur !== undefined) took[name.trim()] = Number(dur);
  }
  return took;
}
