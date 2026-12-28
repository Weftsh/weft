// Live Vercel → Weft calculator: syncs the form to the URL, calls POST /api/tools/vercel-savings with
// source web-widget, and draws a PNG receipt for sharing.

import { answersOf } from "./tool-answers.ts";

interface MoneyLine {
  label: string;
  amount_usd: number;
}

interface SavingsAnswer {
  vercel: { total_usd: number; lines: MoneyLine[] };
  weft: {
    total_usd: number;
    lines: MoneyLine[];
    droplet: { slug: string; count: number; unit_usd: number; rationale: string };
  };
  savings: { monthly_usd: number; annual_usd: number; percent: number };
}

const PARAMS = [
  "team_seats",
  "monthly_bandwidth_gb",
  "function_gb_hours",
  "function_invocations",
  "image_optimizations",
  "build_minutes",
  "server_count",
] as const;

const money = (n: number) =>
  new Intl.NumberFormat("en-US", { style: "currency", currency: "USD", maximumFractionDigits: 2 }).format(n);

/** The last answer, held here: analytics records the attributes of what is clicked, and those around it. */
let last: SavingsAnswer | undefined;

const bills = answersOf<SavingsAnswer>("vercel-savings", "Could not reach the calculator API.");

function root(): HTMLElement | null {
  return document.querySelector("[data-vercel-calculator]");
}

function formOf(el: HTMLElement): HTMLFormElement {
  return el.querySelector("#calc-form") as HTMLFormElement;
}

function readParams(form: HTMLFormElement): Record<string, number> {
  const data = new FormData(form);
  const body: Record<string, number> = {};
  for (const key of PARAMS) {
    const raw = String(data.get(key) ?? "").trim();
    if (raw === "") continue;
    const value = Number(raw);
    if (Number.isFinite(value)) body[key] = value;
  }
  return body;
}

function applyUrlToForm(form: HTMLFormElement): void {
  const url = new URL(location.href);
  for (const key of PARAMS) {
    const value = url.searchParams.get(key);
    const input = form.elements.namedItem(key);
    if (value !== null && input instanceof HTMLInputElement) input.value = value;
  }
}

function writeUrl(body: Record<string, number>): void {
  const url = new URL(location.href);
  for (const key of PARAMS) {
    if (body[key] === undefined) url.searchParams.delete(key);
    else url.searchParams.set(key, String(body[key]));
  }
  history.replaceState(null, "", url);
}

function fillLines(list: HTMLUListElement, lines: MoneyLine[]): void {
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

function drawReceipt(canvas: HTMLCanvasElement, answer: SavingsAnswer): void {
  const ctx = canvas.getContext("2d");
  if (!ctx) return;
  const w = canvas.width;
  const h = canvas.height;
  ctx.fillStyle = "#f4f1ea";
  ctx.fillRect(0, 0, w, h);
  ctx.fillStyle = "#c96442";
  ctx.fillRect(0, 0, w, 10);
  ctx.fillStyle = "#1f1e1b";
  ctx.font = "500 28px Schibsted Grotesk, sans-serif";
  ctx.fillText("weft.sh · Vercel bill → Weft", 64, 72);
  ctx.font = "400 64px Newsreader, Georgia, serif";
  ctx.fillText(`${money(answer.savings.monthly_usd)} / month saved`, 64, 160);
  ctx.font = "400 28px Schibsted Grotesk, sans-serif";
  ctx.fillStyle = "#45423b";
  ctx.fillText(
    `${money(answer.savings.annual_usd)} / year · ${answer.savings.percent}% · ${answer.weft.droplet.count}× ${answer.weft.droplet.slug}`,
    64,
    210,
  );
  ctx.fillStyle = "#1f1e1b";
  ctx.font = "500 22px Schibsted Grotesk, sans-serif";
  ctx.fillText("Vercel Pro", 64, 300);
  ctx.fillText("Weft + DigitalOcean", 640, 300);
  ctx.font = "400 48px Newsreader, Georgia, serif";
  ctx.fillText(money(answer.vercel.total_usd), 64, 370);
  ctx.fillText(money(answer.weft.total_usd), 640, 370);
  ctx.font = "400 18px Schibsted Grotesk, sans-serif";
  ctx.fillStyle = "#68645b";
  let y = 420;
  for (const line of answer.vercel.lines.slice(0, 4)) {
    ctx.fillText(`${line.label}: ${money(line.amount_usd)}`, 64, y);
    y += 28;
  }
  y = 420;
  for (const line of answer.weft.lines) {
    ctx.fillText(`${line.label}: ${money(line.amount_usd)}`, 640, y);
    y += 28;
  }
  ctx.fillStyle = "#68645b";
  ctx.fillText("Estimate only · rates as published on weft.sh/llms.txt", 64, h - 48);
}

function calculating(el: HTMLElement): void {
  const status = el.querySelector("#calc-status") as HTMLElement;
  status.dataset.tone = "";
  status.textContent = "Calculating…";
}

function draw(el: HTMLElement, answer: SavingsAnswer): void {
  (el.querySelector("#vercel-total") as HTMLElement).textContent = money(answer.vercel.total_usd);
  (el.querySelector("#weft-total") as HTMLElement).textContent = money(answer.weft.total_usd);
  fillLines(el.querySelector("#vercel-lines") as HTMLUListElement, answer.vercel.lines);
  fillLines(el.querySelector("#weft-lines") as HTMLUListElement, answer.weft.lines);
  (el.querySelector("#droplet-note") as HTMLElement).textContent = answer.weft.droplet.rationale;
  (el.querySelector("#savings-monthly") as HTMLElement).textContent = money(answer.savings.monthly_usd);
  (el.querySelector("#savings-annual") as HTMLElement).textContent = money(answer.savings.annual_usd);
  (el.querySelector("#savings-percent") as HTMLElement).textContent = String(answer.savings.percent);
  (el.querySelector("#calc-compare") as HTMLElement).hidden = false;
  (el.querySelector("#calc-savings") as HTMLElement).hidden = false;
  (el.querySelector("#calc-status") as HTMLElement).textContent = "Updated.";
  last = answer;
  drawReceipt(document.querySelector("#receipt-canvas") as HTMLCanvasElement, answer);
}

function refuse(el: HTMLElement, words: string): void {
  const status = el.querySelector("#calc-status") as HTMLElement;
  status.dataset.tone = "error";
  status.textContent = words;
  (el.querySelector("#calc-compare") as HTMLElement).hidden = true;
  (el.querySelector("#calc-savings") as HTMLElement).hidden = true;
}

async function refresh(el: HTMLElement): Promise<void> {
  const body = readParams(formOf(el));
  writeUrl(body);
  calculating(el);
  const told = await bills.ask(body);
  if (told.is === "late") return;
  if (told.is === "refused") return refuse(el, told.words);
  try {
    draw(el, told.answer);
  } catch (error) {
    // An answer without what the page shows, as from a control plane newer than this page.
    refuse(el, error instanceof Error ? error.message : "The answer could not be read.");
  }
}

function boot(): void {
  const el = root();
  if (!el) return;
  const form = formOf(el);
  applyUrlToForm(form);
  let timer = 0;
  const schedule = () => {
    bills.changed();
    calculating(el);
    window.clearTimeout(timer);
    timer = window.setTimeout(() => void refresh(el), 180);
  };
  form.addEventListener("input", schedule);
  form.addEventListener("change", schedule);
  void refresh(el);

  el.querySelector("#copy-link")?.addEventListener("click", async () => {
    await navigator.clipboard.writeText(location.href);
    const status = el.querySelector("#calc-status") as HTMLElement;
    status.dataset.tone = "";
    status.textContent = "Share link copied.";
  });

  el.querySelector("#download-receipt")?.addEventListener("click", () => {
    const canvas = document.querySelector("#receipt-canvas") as HTMLCanvasElement;
    if (last) drawReceipt(canvas, last);
    const link = document.createElement("a");
    link.download = "weft-vercel-savings.png";
    link.href = canvas.toDataURL("image/png");
    link.click();
  });
}

boot();
