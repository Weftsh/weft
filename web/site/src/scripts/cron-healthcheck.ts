// Cron expression builder + HTTP healthcheck probe snippets. Client-side only.

import { CRON_PRESETS, fieldsToExpression, parseCron, type CronFields } from "../tools/cron-healthcheck/cron.ts";
import { buildHealthcheck } from "../tools/cron-healthcheck/healthcheck.ts";
import { keepInAddress, typedInAddress } from "./typed-address.ts";

function root(): HTMLElement | null {
  return document.querySelector("[data-cron-health]");
}

function readFields(form: HTMLFormElement): CronFields {
  const data = new FormData(form);
  return {
    minute: String(data.get("minute") ?? "*"),
    hour: String(data.get("hour") ?? "*"),
    dayOfMonth: String(data.get("dayOfMonth") ?? "*"),
    month: String(data.get("month") ?? "*"),
    dayOfWeek: String(data.get("dayOfWeek") ?? "*"),
  };
}

function currentCronExpression(el: HTMLElement): string {
  const form = el.querySelector("#cron-form") as HTMLFormElement;
  const expressionInput = el.querySelector("#cron-expression") as HTMLInputElement;
  const fromFields = fieldsToExpression(readFields(form));
  return expressionInput.value.trim() || fromFields;
}

function renderCron(el: HTMLElement): void {
  const form = el.querySelector("#cron-form") as HTMLFormElement;
  const expressionInput = el.querySelector("#cron-expression") as HTMLInputElement;
  const summary = el.querySelector("#cron-summary") as HTMLElement;
  const next = el.querySelector("#cron-next") as HTMLElement;
  const status = el.querySelector("#cron-status") as HTMLElement;

  const fromFields = fieldsToExpression(readFields(form));
  if (document.activeElement !== expressionInput) {
    expressionInput.value = fromFields;
  }
  const expression = expressionInput.value.trim() || fromFields;
  const result = parseCron(expression);
  if (!result.ok) {
    status.dataset.tone = "error";
    status.textContent = result.error ?? "Invalid cron.";
    summary.textContent = "";
    next.replaceChildren();
    renderHealth(el);
    return;
  }
  status.dataset.tone = "";
  status.textContent = `Expression ${result.expression}`;
  summary.textContent = result.summary ?? "";
  next.replaceChildren(
    ...(result.next_runs ?? []).map((run) => {
      const li = document.createElement("li");
      li.textContent = run;
      return li;
    }),
  );

  keepInAddress("cron", result.expression ?? "");
  renderHealth(el);
}

function renderHealth(el: HTMLElement): void {
  const form = el.querySelector("#health-form") as HTMLFormElement;
  const data = new FormData(form);
  const cron = parseCron(currentCronExpression(el));
  const result = buildHealthcheck({
    method: String(data.get("method") ?? "GET") === "HEAD" ? "HEAD" : "GET",
    path: String(data.get("path") ?? "/health"),
    expected_status: Number(data.get("expected_status") ?? 200),
    timeout_seconds: Number(data.get("timeout_seconds") ?? 5),
    host: String(data.get("host") ?? ""),
    schedule: cron.ok ? cron.expression : currentCronExpression(el),
  });
  (el.querySelector("#health-curl") as HTMLElement).textContent = result.curl;
  (el.querySelector("#health-platform") as HTMLElement).textContent = result.platform_json;
  const notes = el.querySelector("#health-notes") as HTMLElement;
  notes.replaceChildren(
    ...result.notes.map((note) => {
      const li = document.createElement("li");
      li.textContent = note;
      return li;
    }),
  );
}

function applyExpressionToFields(form: HTMLFormElement, expression: string): void {
  const parts = expression.trim().split(/\s+/);
  if (parts.length !== 5) return;
  const keys = ["minute", "hour", "dayOfMonth", "month", "dayOfWeek"] as const;
  keys.forEach((key, i) => {
    const input = form.elements.namedItem(key);
    if (input instanceof HTMLInputElement) input.value = parts[i]!;
  });
}

function boot(): void {
  const el = root();
  if (!el) return;
  const cronForm = el.querySelector("#cron-form") as HTMLFormElement;
  const expressionInput = el.querySelector("#cron-expression") as HTMLInputElement;
  const preset = el.querySelector("#cron-preset") as HTMLSelectElement;
  const healthForm = el.querySelector("#health-form") as HTMLFormElement;

  const cronFromAddress = () => {
    const named = typedInAddress("cron");
    if (!named) return;
    expressionInput.value = named;
    applyExpressionToFields(cronForm, named);
  };
  cronFromAddress();
  // A link opened over this page changes the fragment alone, which loads nothing.
  window.addEventListener("hashchange", () => {
    cronFromAddress();
    renderCron(el);
  });

  preset.addEventListener("change", () => {
    const found = CRON_PRESETS.find((p) => p.id === preset.value);
    if (!found) return;
    expressionInput.value = found.expression;
    applyExpressionToFields(cronForm, found.expression);
    renderCron(el);
  });

  cronForm.addEventListener("input", () => {
    preset.value = "";
    renderCron(el);
  });
  expressionInput.addEventListener("input", () => {
    preset.value = "";
    applyExpressionToFields(cronForm, expressionInput.value);
    renderCron(el);
  });

  healthForm.addEventListener("input", () => renderHealth(el));
  healthForm.addEventListener("change", () => renderHealth(el));

  el.querySelector("#cron-copy")?.addEventListener("click", async () => {
    await navigator.clipboard.writeText(expressionInput.value.trim());
    const status = el.querySelector("#cron-status") as HTMLElement;
    status.dataset.tone = "";
    status.textContent = "Cron expression copied.";
  });
  el.querySelector("#health-copy-curl")?.addEventListener("click", async () => {
    await navigator.clipboard.writeText((el.querySelector("#health-curl") as HTMLElement).textContent ?? "");
  });
  el.querySelector("#health-copy-platform")?.addEventListener("click", async () => {
    await navigator.clipboard.writeText((el.querySelector("#health-platform") as HTMLElement).textContent ?? "");
  });

  renderCron(el);
}

boot();
