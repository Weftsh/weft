// docker-compose.yml → Weft converter: examples, client-side parse + commands.

import { COMPOSE_EXAMPLES, convertCompose } from "../tools/compose-to-weft/convert.ts";
import { parseCompose } from "../tools/compose-to-weft/parse.ts";
import { keepInAddress, typedInAddress } from "./typed-address.ts";

function root(): HTMLElement | null {
  return document.querySelector("[data-compose-to-weft]");
}

function render(): void {
  const el = root();
  if (!el) return;
  const source = el.querySelector("#compose-source") as HTMLTextAreaElement;
  const project = el.querySelector("#compose-project") as HTMLInputElement;
  const status = el.querySelector("#compose-status") as HTMLElement;
  const commands = el.querySelector("#compose-commands") as HTMLElement;
  const services = el.querySelector("#compose-services") as HTMLElement;
  const notes = el.querySelector("#compose-notes") as HTMLElement;
  const platform = el.querySelector("#compose-platform") as HTMLElement;
  const results = el.querySelector("#compose-results") as HTMLElement;

  const parsed = parseCompose(source.value);
  const result = convertCompose(parsed, project.value);
  results.hidden = false;

  commands.replaceChildren(
    ...result.commands.map((line) => {
      const li = document.createElement("li");
      const code = document.createElement("code");
      code.textContent = line;
      li.append(code);
      return li;
    }),
  );

  services.replaceChildren(
    ...result.services.map((service) => {
      const article = document.createElement("article");
      article.className = "svc";
      const h = document.createElement("h3");
      h.textContent = `${service.name} · ${service.role}`;
      article.append(h);
      if (service.ports.length) {
        const p = document.createElement("p");
        p.textContent = `Host ports: ${service.ports.join(", ")}`;
        article.append(p);
      }
      const ul = document.createElement("ul");
      for (const note of service.notes) {
        const li = document.createElement("li");
        li.textContent = note;
        ul.append(li);
      }
      article.append(ul);
      return article;
    }),
  );

  notes.replaceChildren(
    ...result.notes.map((note) => {
      const li = document.createElement("li");
      li.textContent = note;
      return li;
    }),
  );
  platform.textContent = result.platform_json_snippet;
  status.dataset.tone = parsed.services.length === 0 ? "error" : "";
  status.textContent =
    parsed.services.length === 0
      ? (parsed.warnings[0] ?? "Nothing to convert.")
      : `Converted ${parsed.services.length} service${parsed.services.length === 1 ? "" : "s"} → project ${result.project_name}.`;
}

function boot(): void {
  const el = root();
  if (!el) return;
  const source = el.querySelector("#compose-source") as HTMLTextAreaElement;
  const project = el.querySelector("#compose-project") as HTMLInputElement;
  const presets = el.querySelector("#compose-preset") as HTMLSelectElement;

  const preset = new URLSearchParams(location.search).get("preset");
  if (preset && COMPOSE_EXAMPLES[preset]) {
    presets.value = preset;
    source.value = COMPOSE_EXAMPLES[preset]!;
  } else if (!source.value.trim()) {
    source.value = COMPOSE_EXAMPLES["node-api"]!;
  }
  const nameFromAddress = () => {
    const name = typedInAddress("project");
    if (name) project.value = name;
  };
  nameFromAddress();

  presets.addEventListener("change", () => {
    const example = COMPOSE_EXAMPLES[presets.value];
    if (example) source.value = example;
    const next = new URL(location.href);
    if (presets.value) next.searchParams.set("preset", presets.value);
    else next.searchParams.delete("preset");
    history.replaceState(null, "", next);
    render();
  });
  source.addEventListener("input", () => {
    presets.value = "";
    render();
  });
  project.addEventListener("input", () => {
    keepInAddress("project", project.value.trim());
    render();
  });
  // A link opened over this page changes the fragment alone, which loads nothing.
  window.addEventListener("hashchange", () => {
    nameFromAddress();
    render();
  });

  el.querySelector("#compose-copy-commands")?.addEventListener("click", async () => {
    const lines = [...el.querySelectorAll<HTMLElement>("#compose-commands code")].map((n) => n.textContent ?? "");
    await navigator.clipboard.writeText(lines.join("\n"));
    const status = el.querySelector("#compose-status") as HTMLElement;
    status.dataset.tone = "";
    status.textContent = "Commands copied.";
  });
  el.querySelector("#compose-copy-platform")?.addEventListener("click", async () => {
    const platform = el.querySelector("#compose-platform") as HTMLElement;
    await navigator.clipboard.writeText(platform.textContent ?? "");
    const status = el.querySelector("#compose-status") as HTMLElement;
    status.dataset.tone = "";
    status.textContent = "platform.json snippet copied.";
  });

  render();
}

boot();
