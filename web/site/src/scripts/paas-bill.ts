// Live Railway / Render / Heroku → Weft bill calculator: URL state, client-side estimate.

import { calculatePaasBill } from "../tools/paas-bill/calculate.ts";
import type { DataSize, ServiceSize } from "../tools/paas-bill/rates.ts";

const PARAMS = [
  "web_services",
  "workers",
  "service_size",
  "postgres",
  "redis",
  "monthly_bandwidth_gb",
  "team_seats",
  "server_count",
] as const;

const money = (n: number) =>
  new Intl.NumberFormat("en-US", { style: "currency", currency: "USD", maximumFractionDigits: 2 }).format(n);

function root(): HTMLElement | null {
  return document.querySelector("[data-paas-bill]");
}

function formOf(el: HTMLElement): HTMLFormElement {
  return el.querySelector("#paas-form") as HTMLFormElement;
}

function readInput(form: HTMLFormElement) {
  const data = new FormData(form);
  const num = (key: string, fallback: number) => {
    const raw = String(data.get(key) ?? "").trim();
    if (raw === "") return fallback;
    const value = Number(raw);
    return Number.isFinite(value) ? value : fallback;
  };
  const serverRaw = String(data.get("server_count") ?? "").trim();
  const serviceSizes: ServiceSize[] = ["starter", "standard", "pro"];
  const dataSizes: DataSize[] = ["none", "starter", "standard", "pro"];
  const serviceRaw = String(data.get("service_size") ?? "standard");
  const postgresRaw = String(data.get("postgres") ?? "none");
  const redisRaw = String(data.get("redis") ?? "none");
  return {
    web_services: Math.max(0, Math.round(num("web_services", 1))),
    workers: Math.max(0, Math.round(num("workers", 1))),
    service_size: (serviceSizes.includes(serviceRaw as ServiceSize) ? serviceRaw : "standard") as ServiceSize,
    postgres: (dataSizes.includes(postgresRaw as DataSize) ? postgresRaw : "none") as DataSize,
    redis: (dataSizes.includes(redisRaw as DataSize) ? redisRaw : "none") as DataSize,
    monthly_bandwidth_gb: Math.max(0, num("monthly_bandwidth_gb", 100)),
    team_seats: Math.max(0, Math.round(num("team_seats", 2))),
    server_count: serverRaw === "" ? undefined : Math.max(1, Math.round(Number(serverRaw))),
  };
}

function applyUrlToForm(form: HTMLFormElement): void {
  const url = new URL(location.href);
  for (const key of PARAMS) {
    const value = url.searchParams.get(key);
    const input = form.elements.namedItem(key);
    if (value === null) continue;
    if (input instanceof HTMLSelectElement) {
      const allowed = [...input.options].some((option) => option.value === value);
      if (allowed) input.value = value;
      continue;
    }
    if (input instanceof HTMLInputElement) input.value = value;
  }
}

function writeUrl(form: HTMLFormElement): void {
  const url = new URL(location.href);
  const data = new FormData(form);
  for (const key of PARAMS) {
    const raw = String(data.get(key) ?? "").trim();
    if (raw === "") url.searchParams.delete(key);
    else url.searchParams.set(key, raw);
  }
  history.replaceState(null, "", url);
}

function fillLines(list: HTMLUListElement, lines: { label: string; amount_usd: number }[]): void {
  list.replaceChildren(
    ...lines.map((line) => {
      const li = document.createElement("li");
      const label = document.createElement("span");
      label.textContent = line.label;
      const amount = document.createElement("span");
      amount.textContent = money(line.amount_usd);
      li.append(label, amount);
      return li;
    }),
  );
}

function render(): void {
  const el = root();
  if (!el) return;
  const form = formOf(el);
  const status = el.querySelector("#paas-status") as HTMLElement;
  const compare = el.querySelector("#paas-compare") as HTMLElement;
  const savings = el.querySelector("#paas-savings") as HTMLElement;
  try {
    const input = readInput(form);
    if (input.web_services + input.workers < 1) {
      status.dataset.tone = "error";
      status.textContent = "Add at least one web service or worker.";
      compare.hidden = true;
      savings.hidden = true;
      return;
    }
    const result = calculatePaasBill(input);
    fillLines(el.querySelector("#railway-lines") as HTMLUListElement, result.railway.lines);
    fillLines(el.querySelector("#render-lines") as HTMLUListElement, result.render.lines);
    fillLines(el.querySelector("#heroku-lines") as HTMLUListElement, result.heroku.lines);
    fillLines(el.querySelector("#weft-lines") as HTMLUListElement, result.weft.lines);
    (el.querySelector("#railway-total") as HTMLElement).textContent = money(result.railway.total_usd);
    (el.querySelector("#render-total") as HTMLElement).textContent = money(result.render.total_usd);
    (el.querySelector("#heroku-total") as HTMLElement).textContent = money(result.heroku.total_usd);
    (el.querySelector("#weft-total") as HTMLElement).textContent = money(result.weft.total_usd);
    (el.querySelector("#droplet-note") as HTMLElement).textContent = result.weft.droplet_rationale;
    compare.hidden = false;

    const monthly = result.savings_vs_cheapest.monthly_usd;
    const savingsMonthly = el.querySelector("#savings-monthly") as HTMLElement;
    const savingsAnnual = el.querySelector("#savings-annual") as HTMLElement;
    const savingsPercent = el.querySelector("#savings-percent") as HTMLElement;
    const savingsLabel = el.querySelector("#savings-label") as HTMLElement;
    const cheapestTitle =
      result.cheapest_paas === "railway" ? "Railway" : result.cheapest_paas === "render" ? "Render" : "Heroku";
    if (monthly >= 0) {
      savingsMonthly.textContent = money(monthly);
      savingsLabel.textContent = `saved / month vs ${cheapestTitle}`;
    } else {
      savingsMonthly.textContent = money(-monthly);
      savingsLabel.textContent = `more / month than ${cheapestTitle} (unusual — check seats)`;
    }
    savingsAnnual.textContent = money(Math.abs(result.savings_vs_cheapest.annual_usd));
    savingsPercent.textContent = String(Math.abs(result.savings_vs_cheapest.percent));
    savings.hidden = false;
    status.dataset.tone = "";
    status.textContent = result.rates_note;
    writeUrl(form);
  } catch (error) {
    status.dataset.tone = "error";
    status.textContent = error instanceof Error ? error.message : "Could not calculate.";
  }
}

function boot(): void {
  const el = root();
  if (!el) return;
  const form = formOf(el);
  applyUrlToForm(form);
  form.addEventListener("input", () => render());
  form.addEventListener("change", () => render());
  el.querySelector("#copy-link")?.addEventListener("click", async () => {
    await navigator.clipboard.writeText(location.href);
    const status = el.querySelector("#paas-status") as HTMLElement;
    status.dataset.tone = "";
    status.textContent = "Share link copied.";
  });
  render();
}

boot();
