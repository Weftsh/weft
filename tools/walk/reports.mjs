// What an area writes of a list that holds more than its own doing, so that it reads the same whatever else is there.

/**
 * What `weft abuse` printed, as text or as JSON, with only the projects `names` in it: it lists every team's, and `places`
 * takes a project down while `abuse` reads the list.
 */
export const reportsOf = (names) => (out) => {
  if (out.trimStart().startsWith("{")) {
    const all = JSON.parse(out);
    return JSON.stringify(Object.fromEntries(Object.entries(all).map(([kind, list]) => [kind, list.filter((one) => names.includes(one.project))])), null, 2);
  }
  // An entry starts two spaces in, and what belongs to it is six in. What is said around them (how many wait, that none
  // does) is of every area's together, so of that only the heading over our own takedowns is kept.
  const mine = new RegExp(`^ {2}(\\S+ {2})?(${names.join("|")}) \\(`);
  const kept = [];
  let [ours, heading] = [false, []];
  for (const line of out.split("\n")) {
    if (line === "Taken down:") heading = [line];
    if (!line.startsWith("      ")) ours = mine.test(line);
    if (!ours) continue;
    kept.push(...heading, line);
    heading = [];
  }
  return kept.join("\n") || "none of this area's";
};

/**
 * What `weft activity` printed of `caller` (a pattern its lines are read from), sorted: who was refused, once each, and
 * what else `kept` matches. The control plane writes down five refusals of a caller in a minute and then that there were
 * more, so which they are goes by where the minute began.
 */
export const activityOf = (caller, kept) => (out) => {
  const own = out.split("\n").filter((line) => caller.test(line)).map((line) => line.slice(line.search(caller)).trim());
  const lines = own.map((line) => line.replace(/: .* \(refused\)$/, ": refused")).filter((line) => line.endsWith(": refused") || kept.test(line));
  return [...new Set(lines)].sort().join("\n");
};
