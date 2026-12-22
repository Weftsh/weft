// The compose converter: a file in, the projects, files and commands it is on Weft out. All of it in this page.

import { convertCompose } from "../tools/compose-to-weft/convert.ts";
import { COMPOSE_EXAMPLES } from "../tools/compose-to-weft/examples.ts";
import { ComposeError, parseCompose } from "../tools/compose-to-weft/parse.ts";
import { REPO_PLACEHOLDER } from "../tools/common/commands.ts";
import { copies, keep, kept, made, part, sheet, worded } from "./tool-parts.ts";

function start(root: HTMLElement): void {
  const source = part<HTMLTextAreaElement>(root, "compose-source");
  const example = part<HTMLSelectElement>(root, "compose-example");
  const repo = part<HTMLInputElement>(root, "compose-repo");
  const name = part<HTMLInputElement>(root, "compose-name");
  const status = part(root, "compose-status");
  const results = part(root, "compose-results");
  const rows = part(root, "compose-services");

  const show = () => {
    try {
      const moved = convertCompose(parseCompose(source.value), { name: name.value, repo: repo.value });
      const stays = moved.rows.length - moved.projects;
      status.dataset.tone = "";
      status.textContent = `${moved.projects} ${moved.projects === 1 ? "project" : "projects"} on Weft${
        stays > 0 ? `, and ${stays} that ${stays === 1 ? "stays" : "stay"} behind` : ""
      }.`;
      rows.replaceChildren(
        ...moved.rows.flatMap((row) => [
          made("dt", "", row.service),
          made(
            "dd",
            row.project ? "" : "tool-stays",
            made("p", "tool-becomes", ...worded(row.becomes)),
            ...row.notes.map((note) => made("p", "", ...worded(note))),
          ),
        ]),
      );
      part(root, "compose-files-part").hidden = moved.files.length === 0;
      part(root, "compose-files").replaceChildren(
        ...moved.files.map((file) => {
          const says = file.copyOf
            ? `Copy \`${file.copyOf}\` to \`${file.path}\`, and end the copy with:`
            : `A new file, \`${file.path}\`:`;
          return made("div", "", made("p", "tool-says", ...worded(says)), sheet(file.path, file.lines));
        }),
      );
      part(root, "compose-commands").textContent = moved.commands;
      part(root, "compose-owner").hidden = !moved.commands.includes(REPO_PLACEHOLDER);
      part(root, "compose-asked-part").hidden = moved.asked.length === 0;
      part(root, "compose-asked").replaceChildren(
        ...moved.asked.map((ask) => made("li", "", ...worded(`\`${ask.name}\` for ${ask.project}: ${ask.why}.`))),
      );
      part(root, "compose-left-part").hidden = moved.left.length === 0;
      part(root, "compose-left").replaceChildren(...moved.left.map((left) => made("li", "", ...worded(left))));
      results.hidden = false;
    } catch (error) {
      if (!(error instanceof ComposeError)) throw error;
      status.dataset.tone = "error";
      status.textContent = error.message;
      rows.replaceChildren();
      results.hidden = true;
    }
  };

  const address = kept();
  const wanted = address.get("example") ?? "node-api";
  example.value = wanted in COMPOSE_EXAMPLES ? wanted : "node-api";
  source.value = COMPOSE_EXAMPLES[example.value] ?? "";
  repo.value = address.get("repo") ?? "";
  name.value = address.get("name") ?? "";
  const remember = () => keep({ example: example.value, repo: repo.value.trim(), name: name.value.trim() });

  example.addEventListener("change", () => {
    source.value = COMPOSE_EXAMPLES[example.value] ?? "";
    remember();
    show();
  });
  source.addEventListener("input", () => {
    example.value = "";
    show();
  });
  for (const field of [repo, name]) {
    field.addEventListener("input", () => {
      remember();
      show();
    });
  }
  copies(part<HTMLButtonElement>(root, "compose-copy"), () => part(root, "compose-commands").textContent ?? "");
  show();
}

const root = document.querySelector<HTMLElement>("[data-compose-to-weft]");
if (root) start(root);
