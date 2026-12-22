// The .env checker: what would go wrong with the file on Weft, and the commands that set the rest. All of it in this
// page: the file itself is kept nowhere, not even in the address.

import { checkEnv, ENV_EXAMPLE, type Finding } from "../tools/env-linter/lint.ts";
import { keep, kept, made, part, sheets, worded } from "./tool-parts.ts";

/** Rows drawn at most: a file with more to say of it than this has the same thing wrong all through. */
const MOST_ROWS = 200;

/** One row for each variable, however much there is to say of it. */
function rows(findings: readonly Finding[]): HTMLElement[] {
  const all: { head: string; found: Finding[] }[] = [];
  for (const finding of findings) {
    const line = finding.line === 0 ? "The file" : `Line ${finding.line}`;
    const head = finding.name ? `${line}, ${finding.name}` : line;
    const last = all.at(-1);
    if (last?.head === head) last.found.push(finding);
    else all.push({ head, found: [finding] });
  }
  const drawn = all
    .slice(0, MOST_ROWS)
    .flatMap(({ head, found }) => [
      made("dt", "", head),
      made(
        "dd",
        found.some(({ fix }) => fix) ? "" : "tool-stays",
        ...found.map(({ words }) => made("p", "", ...worded(words))),
      ),
    ]);
  const more = all.length - MOST_ROWS;
  if (more > 0) drawn.push(made("dt", "", `And ${more.toLocaleString("en-US")} more`), made("dd", "tool-stays"));
  return drawn;
}

function start(root: HTMLElement): void {
  const source = part<HTMLTextAreaElement>(root, "env-source");
  const project = part<HTMLInputElement>(root, "env-project");
  const status = part(root, "env-status");
  const results = part(root, "env-results");

  const show = () => {
    const checked = checkEnv(source.value, project.value);
    if ("refused" in checked) {
      status.dataset.tone = "error";
      status.textContent = checked.refused;
      part(root, "env-findings").replaceChildren();
      results.hidden = true;
      return;
    }
    const { findings, commands, set, left, asked } = checked;
    const fixes = new Set(findings.filter(({ fix }) => fix).map(({ line }) => line)).size;
    status.dataset.tone = "";
    status.textContent =
      set + left + findings.length === 0
        ? "Paste a .env file."
        : `${set} to set, ${left} left out, ${fixes === 0 ? "nothing" : fixes} to fix first.`;
    part(root, "env-findings").replaceChildren(...rows(findings));
    part(root, "env-commands").textContent = commands;
    part(root, "env-fix-first").hidden = fixes === 0;
    part(root, "env-asked-part").hidden = asked.length === 0;
    part(root, "env-asked").replaceChildren(
      ...asked.map(({ name, why }) => made("li", "", ...worded(`\`${name}\`: ${why}.`))),
    );
    results.hidden = set === 0;
  };

  source.value = ENV_EXAMPLE;
  project.value = kept().get("project") ?? "";
  source.addEventListener("input", show);
  project.addEventListener("input", () => {
    keep({ project: project.value.trim() });
    show();
  });
  sheets(root);
  show();
}

const root = document.querySelector<HTMLElement>("[data-env-linter]");
if (root) start(root);
