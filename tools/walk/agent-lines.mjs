// What the walk reads of what an agent printed, whose lines begin with their level (bins/agent/src/lines.rs).

/** How the agent runs apps and builds, in its own words as it starts, without their level. */
export const howTheyRun = (printed) => printed.split("\n").flatMap((line) => /^ *[A-Z]+ ((apps|builds) run .*)$/.exec(line)?.[1] ?? []);

/** All it printed, on one line: a step that failed keeps only the first few of what it is given. */
export const onOneLine = (printed) => printed.split("\n").map((line) => line.trim()).filter(Boolean).join("; ") || "nothing";
