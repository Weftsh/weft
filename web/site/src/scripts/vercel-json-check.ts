// vercel.json compatibility widget: presets, POST /api/tools/vercel-json-check, shareable summary.

import { answersOf } from "./tool-answers.ts";

interface FeatureNote {
  path: string;
  message: string;
  weft?: string;
}

interface CheckAnswer {
  supported: FeatureNote[];
  mapped: FeatureNote[];
  warnings: FeatureNote[];
  unsupported: FeatureNote[];
  fatal: FeatureNote | null;
  grade: string;
  summary: string;
  source: string;
}

const PRESETS: Record<string, object> = {
  "next-rewrites-headers": {
    rewrites: [{ source: "/blog/:slug", destination: "/news/:slug" }],
    headers: [
      {
        source: "/(.*)",
        headers: [
          { key: "X-Frame-Options", value: "DENY" },
          { key: "X-Content-Type-Options", value: "nosniff" },
        ],
      },
    ],
    cleanUrls: true,
  },
  "redirects-crons": {
    redirects: [
      { source: "/old", destination: "/new", permanent: true },
      { source: "/tmp", destination: "/t", statusCode: 302 },
    ],
    crons: [{ path: "/api/cleanup", schedule: "0 5 * * *" }],
    functions: { "api/*.js": { maxDuration: 30 } },
  },
  "unsupported-edge-kv": {
    rewrites: [{ source: "/(.*)", destination: "/index.html" }],
    regions: ["iad1"],
    functions: {
      "api/edge.ts": { runtime: "edge", memory: 1024, maxDuration: 10 },
    },
    kv: { store: "sessions" },
    edge: { regions: ["iad1"] },
  },
};

/** The last answer, held here: analytics records the attributes of what is clicked, and those around it. */
let last: CheckAnswer | undefined;

const checks = answersOf<CheckAnswer>("vercel-json-check", "Could not reach the API.");

function root(): HTMLElement | null {
  return document.querySelector("[data-vercel-json-check]");
}

function editor(el: HTMLElement): HTMLTextAreaElement {
  return el.querySelector("#vj-editor") as HTMLTextAreaElement;
}

function listNotes(ul: HTMLUListElement, notes: FeatureNote[], empty: string): void {
  if (notes.length === 0) {
    const li = document.createElement("li");
    li.className = "empty";
    li.textContent = empty;
    ul.replaceChildren(li);
    return;
  }
  ul.replaceChildren(
    ...notes.map((note) => {
      const li = document.createElement("li");
      li.className = "vj-note";
      const path = document.createElement("code");
      path.className = "vj-note-path";
      path.textContent = note.path;
      const msg = document.createElement("span");
      msg.className = "vj-note-msg";
      msg.textContent = note.weft ? `${note.message} · Weft: ${note.weft}` : note.message;
      li.append(path, msg);
      return li;
    }),
  );
}

function draw(el: HTMLElement, answer: CheckAnswer): void {
  const grade = el.querySelector("#vj-grade") as HTMLElement;
  const summary = el.querySelector("#vj-summary") as HTMLElement;
  const card = el.querySelector("#vj-card") as HTMLElement;
  grade.textContent = answer.grade;
  grade.dataset.grade = answer.grade;
  summary.textContent = answer.summary;
  card.hidden = false;
  listNotes(el.querySelector("#vj-supported") as HTMLUListElement, answer.supported, "None");
  listNotes(el.querySelector("#vj-mapped") as HTMLUListElement, answer.mapped, "None");
  listNotes(el.querySelector("#vj-warnings") as HTMLUListElement, answer.warnings, "None");
  listNotes(el.querySelector("#vj-unsupported") as HTMLUListElement, answer.unsupported, "None");
  const fatal = el.querySelector("#vj-fatal") as HTMLElement;
  if (answer.fatal) {
    fatal.hidden = false;
    fatal.textContent = `${answer.fatal.path}: ${answer.fatal.message}`;
  } else {
    fatal.hidden = true;
    fatal.textContent = "";
  }
  (el.querySelector("#vj-status") as HTMLElement).textContent = "Updated.";
  last = answer;
}

function refuse(el: HTMLElement, words: string): void {
  const status = el.querySelector("#vj-status") as HTMLElement;
  status.dataset.tone = "error";
  status.textContent = words;
}

async function check(el: HTMLElement): Promise<void> {
  const status = el.querySelector("#vj-status") as HTMLElement;
  const text = editor(el).value;
  status.dataset.tone = "";
  status.textContent = "Checking…";
  // A press that asks nothing makes the one before it an old one too.
  checks.changed();
  let documentJson: unknown;
  try {
    documentJson = JSON.parse(text);
  } catch {
    return refuse(el, "Editor must hold valid JSON.");
  }
  const told = await checks.ask({ vercel_json: documentJson });
  if (told.is === "late") return;
  if (told.is === "refused") return refuse(el, told.words);
  try {
    draw(el, told.answer);
  } catch (error) {
    // An answer without what the page shows, as from a control plane newer than this page.
    refuse(el, error instanceof Error ? error.message : "The answer could not be read.");
  }
}

function applyPreset(el: HTMLElement, id: string): void {
  const preset = PRESETS[id];
  if (!preset) return;
  editor(el).value = JSON.stringify(preset, null, 2);
  const url = new URL(location.href);
  url.searchParams.set("preset", id);
  history.replaceState(null, "", url);
  void check(el);
}

function boot(): void {
  const el = root();
  if (!el) return;
  const url = new URL(location.href);
  const preset = url.searchParams.get("preset") ?? "next-rewrites-headers";
  if (PRESETS[preset]) applyPreset(el, preset);
  else {
    editor(el).value = JSON.stringify(PRESETS["next-rewrites-headers"], null, 2);
    void check(el);
  }

  el.querySelectorAll("[data-preset]").forEach((button) => {
    button.addEventListener("click", () => {
      const id = (button as HTMLElement).dataset.preset;
      if (id) applyPreset(el, id);
    });
  });

  el.querySelector("#vj-run")?.addEventListener("click", () => void check(el));
  editor(el).addEventListener("keydown", (event) => {
    if ((event.metaKey || event.ctrlKey) && event.key === "Enter") {
      event.preventDefault();
      void check(el);
    }
  });

  el.querySelector("#vj-copy")?.addEventListener("click", async () => {
    if (!last) return;
    const text = `Weft vercel.json compatibility: grade ${last.grade}\n${last.summary}\n${location.href}`;
    await navigator.clipboard.writeText(text);
    const status = el.querySelector("#vj-status") as HTMLElement;
    status.dataset.tone = "";
    status.textContent = "Summary copied.";
  });
}

boot();
