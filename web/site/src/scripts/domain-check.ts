// Domain readiness widget: POST /api/tools/domain-check with source web-widget.

import { answersOf } from "./tool-answers.ts";

type Advice = {
  domain: string;
  zone: string;
  apex: boolean;
  can_have_public_certificate: boolean;
  recommended: {
    dns: { type: string; name: string; zone: string; value: string; note: string };
    caa: { tag: string; value: string }[];
  };
  https: string;
};

/** The last answer, held here: analytics records the attributes of what is clicked, and those around it. */
let last: Advice | undefined;

const advices = answersOf<Advice>("domain-check", "Could not reach the domain API.");

/** The domain this page's address names: in the fragment, which no request carries and analytics leaves out
 *  (`analytics.ts`), or in the query, as links made before 21 December 2026 name it. */
function named(): string | null {
  return (
    new URLSearchParams(location.hash.slice(1)).get("domain") ?? new URLSearchParams(location.search).get("domain")
  );
}

/** What is said of a name no public authority issues certificates for; nothing of any other. */
function noHttps(advice: Advice): string | undefined {
  return advice.can_have_public_certificate ? undefined : `${advice.domain} can't be served over HTTPS.`;
}

function root(): HTMLElement | null {
  return document.querySelector("[data-domain-check]");
}

function draw(el: HTMLElement, advice: Advice): void {
  const dns = advice.recommended.dns;
  (el.querySelector("#dc-summary") as HTMLElement).textContent = advice.apex
    ? `${advice.domain} is a zone apex: use an A or AAAA record.`
    : `${advice.domain} can CNAME to production's Weft name.`;
  const warning = noHttps(advice);
  const warned = el.querySelector("#dc-no-https") as HTMLElement;
  warned.textContent = warning ?? "";
  warned.hidden = warning === undefined;
  (el.querySelector("#dc-caa-part") as HTMLElement).hidden = warning !== undefined;
  const dl = el.querySelector("#dc-dns") as HTMLDListElement;
  dl.replaceChildren();
  for (const [label, value] of [
    ["Type", dns.type],
    ["Name", dns.name],
    ["Zone", dns.zone],
    ["Value", dns.value],
    ["Note", dns.note],
  ] as const) {
    const dt = document.createElement("dt");
    dt.textContent = label;
    const dd = document.createElement("dd");
    dd.textContent = value;
    dl.append(dt, dd);
  }
  const caa = el.querySelector("#dc-caa") as HTMLUListElement;
  caa.replaceChildren();
  for (const row of advice.recommended.caa) {
    const li = document.createElement("li");
    li.textContent = `0 ${row.tag} "${row.value}"`;
    caa.append(li);
  }
  (el.querySelector("#dc-https") as HTMLElement).textContent = advice.https;
  (el.querySelector("#dc-card") as HTMLElement).hidden = false;
  (el.querySelector("#dc-status") as HTMLElement).textContent = "Updated.";
  last = advice;
}

function refuse(el: HTMLElement, words: string): void {
  const status = el.querySelector("#dc-status") as HTMLElement;
  status.dataset.tone = "error";
  status.textContent = words;
  (el.querySelector("#dc-card") as HTMLElement).hidden = true;
}

async function run(el: HTMLElement): Promise<void> {
  const form = el.querySelector("#dc-form") as HTMLFormElement;
  const status = el.querySelector("#dc-status") as HTMLElement;
  const domain = String(new FormData(form).get("domain") ?? "").trim();
  history.replaceState(null, "", `${location.pathname}#${new URLSearchParams({ domain })}`);
  status.dataset.tone = "";
  status.textContent = "Checking…";
  const told = await advices.ask({ domain });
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
  const form = el.querySelector("#dc-form") as HTMLFormElement;
  const checkNamed = () => {
    const domain = named();
    if (!domain) return;
    const field = form.elements.namedItem("domain");
    if (field && "value" in field) (field as HTMLInputElement).value = domain;
    void run(el);
  };
  form.addEventListener("submit", (event) => {
    event.preventDefault();
    void run(el);
  });
  el.querySelector("#dc-copy")?.addEventListener("click", async () => {
    if (!last) return;
    const advice = last;
    const dns = advice.recommended.dns;
    const warning = noHttps(advice);
    const text = [
      `Weft domain readiness for ${advice.domain}`,
      ...(warning ? [warning] : []),
      `DNS: ${dns.type} ${dns.name} → ${dns.value} (zone ${dns.zone})`,
      ...(warning ? [] : [`CAA: ${advice.recommended.caa.map((c) => `${c.tag} ${c.value}`).join(", ")}`]),
      advice.https,
    ].join("\n");
    await navigator.clipboard.writeText(text);
    const status = el.querySelector("#dc-status") as HTMLElement;
    status.dataset.tone = "";
    status.textContent = "Summary copied.";
  });
  // A link opened over this page changes the fragment alone, which loads nothing.
  window.addEventListener("hashchange", checkNamed);
  checkNamed();
}

boot();
