// .env / secrets linter: 100% client-side, never uploads.

import { ENV_EXAMPLE, lintEnv } from "../tools/env-linter/lint.ts";

function root(): HTMLElement | null {
  return document.querySelector("[data-env-linter]");
}

function render(): void {
  const el = root();
  if (!el) return;
  const source = el.querySelector("#env-source") as HTMLTextAreaElement;
  const project = el.querySelector("#env-project") as HTMLInputElement;
  const status = el.querySelector("#env-status") as HTMLElement;
  const issues = el.querySelector("#env-issues") as HTMLElement;
  const commands = el.querySelector("#env-commands") as HTMLElement;
  const results = el.querySelector("#env-results") as HTMLElement;

  const result = lintEnv(source.value, project.value);
  results.hidden = false;

  issues.replaceChildren(
    ...result.issues.map((issue) => {
      const li = document.createElement("li");
      li.dataset.severity = issue.severity;
      const mark = document.createElement("span");
      mark.className = "sev";
      mark.textContent = issue.severity;
      const body = document.createElement("span");
      body.textContent =
        issue.line > 0 ? `Line ${issue.line}${issue.key ? ` · ${issue.key}` : ""}: ${issue.message}` : issue.message;
      li.append(mark, body);
      return li;
    }),
  );

  commands.replaceChildren(
    ...result.weft_commands.map((line) => {
      const li = document.createElement("li");
      const code = document.createElement("code");
      code.textContent = line;
      li.append(code);
      return li;
    }),
  );

  const { errors, warnings, infos, keys } = result.summary;
  status.dataset.tone = errors > 0 ? "error" : warnings > 0 ? "warn" : "";
  status.textContent = `${keys} key${keys === 1 ? "" : "s"} · ${errors} error${errors === 1 ? "" : "s"} · ${warnings} warning${
    warnings === 1 ? "" : "s"
  } · ${infos} note${infos === 1 ? "" : "s"}. Nothing left this browser.`;
}

function boot(): void {
  const el = root();
  if (!el) return;
  const source = el.querySelector("#env-source") as HTMLTextAreaElement;
  const project = el.querySelector("#env-project") as HTMLInputElement;

  if (!source.value.trim()) source.value = ENV_EXAMPLE;

  source.addEventListener("input", () => render());
  project.addEventListener("input", () => render());

  el.querySelector("#env-load-example")?.addEventListener("click", () => {
    source.value = ENV_EXAMPLE;
    render();
  });
  el.querySelector("#env-clear")?.addEventListener("click", () => {
    source.value = "";
    render();
  });
  el.querySelector("#env-copy-commands")?.addEventListener("click", async () => {
    const lines = [...el.querySelectorAll<HTMLElement>("#env-commands code")].map((n) => n.textContent ?? "");
    await navigator.clipboard.writeText(lines.join("\n"));
    const status = el.querySelector("#env-status") as HTMLElement;
    status.dataset.tone = "";
    status.textContent = "weft env set commands copied. Still nothing uploaded.";
  });

  render();
}

boot();
