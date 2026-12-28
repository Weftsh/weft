// Next.js Dockerfile generator: POST /api/tools/nextjs-dockerfile with source web-widget.

import { answersOf } from "./tool-answers.ts";

type Answer = {
  dockerfile: string;
  next_config_snippet: string;
  notes: string[];
};

const dockerfiles = answersOf<Answer>("nextjs-dockerfile", "Could not reach the generator API.");

function root(): HTMLElement | null {
  return document.querySelector("[data-nextjs-dockerfile]");
}

function draw(el: HTMLElement, answer: Answer): void {
  (el.querySelector("#df-dockerfile") as HTMLElement).textContent = answer.dockerfile;
  (el.querySelector("#df-config") as HTMLElement).textContent = answer.next_config_snippet;
  const notes = el.querySelector("#df-notes") as HTMLUListElement;
  notes.replaceChildren();
  for (const note of answer.notes) {
    const li = document.createElement("li");
    li.textContent = note;
    notes.append(li);
  }
  (el.querySelector("#df-out") as HTMLElement).hidden = false;
  (el.querySelector("#df-status") as HTMLElement).textContent = "Updated.";
}

function refuse(el: HTMLElement, words: string): void {
  const status = el.querySelector("#df-status") as HTMLElement;
  status.dataset.tone = "error";
  status.textContent = words;
  (el.querySelector("#df-out") as HTMLElement).hidden = true;
}

async function run(el: HTMLElement): Promise<void> {
  const form = el.querySelector("#df-form") as HTMLFormElement;
  const status = el.querySelector("#df-status") as HTMLElement;
  const data = new FormData(form);
  const body = {
    package_manager: String(data.get("package_manager") ?? "npm"),
    node_major: Number(data.get("node_major") ?? 22),
    output: "standalone",
  };
  const params = new URLSearchParams({
    package_manager: body.package_manager,
    node_major: String(body.node_major),
  });
  history.replaceState(null, "", `${location.pathname}?${params}`);
  status.dataset.tone = "";
  status.textContent = "Generating…";
  const told = await dockerfiles.ask(body);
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
  const form = el.querySelector("#df-form") as HTMLFormElement;
  const params = new URLSearchParams(location.search);
  for (const key of ["package_manager", "node_major"] as const) {
    const value = params.get(key);
    if (!value) continue;
    const field = form.elements.namedItem(key);
    if (field && "value" in field) (field as HTMLInputElement).value = value;
  }
  form.addEventListener("submit", (event) => {
    event.preventDefault();
    void run(el);
  });
  el.querySelector("#df-copy-docker")?.addEventListener("click", async () => {
    const text = (el.querySelector("#df-dockerfile") as HTMLElement).textContent ?? "";
    await navigator.clipboard.writeText(text);
    (el.querySelector("#df-status") as HTMLElement).textContent = "Dockerfile copied.";
  });
  el.querySelector("#df-copy-config")?.addEventListener("click", async () => {
    const text = (el.querySelector("#df-config") as HTMLElement).textContent ?? "";
    await navigator.clipboard.writeText(text);
    (el.querySelector("#df-status") as HTMLElement).textContent = "next.config copied.";
  });
  void run(el);
}

boot();
