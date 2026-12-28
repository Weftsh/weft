// VPS sizing widget: URL state, POST /api/tools/vps-size with source web-widget, PNG stack card.

import { answersOf } from "./tool-answers.ts";

type StackAnswer = {
  stack: { title: string; lines: string[] };
  total_usd: number;
  fit: { rationale: string };
  droplet: { slug: string; count: number; unit_usd: number };
  weft: { platform_usd: number };
  database: { unit_usd: number };
};

/** The last answer, held here: analytics records the attributes of what is clicked, and those around it. */
let last: StackAnswer | undefined;

const sizes = answersOf<StackAnswer>("vps-size", "Could not reach the sizing API.");

function root(): HTMLElement | null {
  return document.querySelector("[data-vps-size]");
}

function formOf(el: HTMLElement): HTMLFormElement {
  return el.querySelector("#vps-form") as HTMLFormElement;
}

function readParams(form: HTMLFormElement): Record<string, string | number> {
  const data = new FormData(form);
  return {
    framework: String(data.get("framework") ?? "next"),
    productions: Number(data.get("productions") ?? 1),
    previews: Number(data.get("previews") ?? 0),
    monthly_bandwidth_gb: Number(data.get("monthly_bandwidth_gb") ?? 0),
    database: String(data.get("database") ?? "none"),
  };
}

function writeUrl(body: Record<string, string | number>): void {
  const params = new URLSearchParams();
  for (const [key, value] of Object.entries(body)) params.set(key, String(value));
  history.replaceState(null, "", `${location.pathname}?${params}`);
}

function applyUrlToForm(form: HTMLFormElement): void {
  const params = new URLSearchParams(location.search);
  for (const [key, value] of params) {
    const field = form.elements.namedItem(key);
    if (field && "value" in field) (field as HTMLInputElement).value = value;
  }
}

function money(n: number): string {
  return `$${n.toFixed(n % 1 === 0 ? 0 : 2)}`;
}

function fillLines(list: HTMLUListElement, lines: string[]): void {
  list.replaceChildren();
  for (const line of lines) {
    const li = document.createElement("li");
    li.textContent = line;
    list.append(li);
  }
}

function drawCard(canvas: HTMLCanvasElement, answer: StackAnswer): void {
  const ctx = canvas.getContext("2d");
  if (!ctx) return;
  const w = canvas.width;
  const h = canvas.height;
  ctx.fillStyle = "#f4f1ea";
  ctx.fillRect(0, 0, w, h);
  ctx.fillStyle = "#1f1e1b";
  ctx.font = "600 48px ui-sans-serif, system-ui, sans-serif";
  ctx.fillText(answer.stack.title, 64, 120);
  ctx.font = "600 72px ui-sans-serif, system-ui, sans-serif";
  ctx.fillText(`${money(answer.total_usd)} / mo`, 64, 220);
  ctx.font = "400 28px ui-sans-serif, system-ui, sans-serif";
  let y = 300;
  for (const line of answer.stack.lines.slice(0, 5)) {
    ctx.fillText(line, 64, y);
    y += 48;
  }
  ctx.fillStyle = "#6b6560";
  ctx.font = "400 22px ui-sans-serif, system-ui, sans-serif";
  ctx.fillText("Estimate · weft.sh/tools/vps-size · open code (FSL)", 64, h - 48);
}

function calculating(el: HTMLElement): void {
  const status = el.querySelector("#vps-status") as HTMLElement;
  status.dataset.tone = "";
  status.textContent = "Calculating…";
}

function draw(el: HTMLElement, answer: StackAnswer): void {
  (el.querySelector("#stack-title") as HTMLElement).textContent = answer.stack.title;
  (el.querySelector("#stack-total") as HTMLElement).textContent = `${money(answer.total_usd)} / month`;
  fillLines(el.querySelector("#stack-lines") as HTMLUListElement, answer.stack.lines);
  (el.querySelector("#stack-fit") as HTMLElement).textContent = answer.fit.rationale;
  (el.querySelector("#vps-stack") as HTMLElement).hidden = false;
  (el.querySelector("#vps-status") as HTMLElement).textContent = "Updated.";
  last = answer;
  drawCard(document.querySelector("#vps-canvas") as HTMLCanvasElement, answer);
}

function refuse(el: HTMLElement, words: string): void {
  const status = el.querySelector("#vps-status") as HTMLElement;
  status.dataset.tone = "error";
  status.textContent = words;
  (el.querySelector("#vps-stack") as HTMLElement).hidden = true;
}

async function refresh(el: HTMLElement): Promise<void> {
  const body = readParams(formOf(el));
  writeUrl(body);
  calculating(el);
  const told = await sizes.ask(body);
  if (told.is === "late") return;
  if (told.is === "refused") return refuse(el, told.words);
  try {
    draw(el, told.answer);
  } catch (error) {
    // An answer without what the card shows, as from a control plane newer than this page.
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
    sizes.changed();
    calculating(el);
    window.clearTimeout(timer);
    timer = window.setTimeout(() => void refresh(el), 180);
  };
  form.addEventListener("input", schedule);
  form.addEventListener("change", schedule);
  void refresh(el);
  el.querySelector("#vps-copy")?.addEventListener("click", async () => {
    await navigator.clipboard.writeText(location.href);
    const status = el.querySelector("#vps-status") as HTMLElement;
    status.dataset.tone = "";
    status.textContent = "Share link copied.";
  });
  el.querySelector("#vps-card")?.addEventListener("click", () => {
    const canvas = document.querySelector("#vps-canvas") as HTMLCanvasElement;
    if (last) drawCard(canvas, last);
    const link = document.createElement("a");
    link.download = "weft-vps-stack.png";
    link.href = canvas.toDataURL("image/png");
    link.click();
  });
}

boot();
