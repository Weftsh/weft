// Domain readiness widget: POST /api/tools/domain-check with source web-widget.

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

function root(): HTMLElement | null {
  return document.querySelector("[data-domain-check]");
}

async function run(el: HTMLElement): Promise<void> {
  const form = el.querySelector("#dc-form") as HTMLFormElement;
  const status = el.querySelector("#dc-status") as HTMLElement;
  const card = el.querySelector("#dc-card") as HTMLElement;
  const domain = String(new FormData(form).get("domain") ?? "").trim();
  const params = new URLSearchParams({ domain });
  history.replaceState(null, "", `${location.pathname}?${params}`);
  status.dataset.tone = "";
  status.textContent = "Checking…";
  try {
    const response = await fetch("/api/tools/domain-check?source=web-widget", {
      method: "POST",
      headers: {
        "content-type": "application/json",
        "x-weft-tool-source": "web-widget",
      },
      body: JSON.stringify({ domain }),
    });
    const payload = await response.json();
    if (!response.ok) {
      status.dataset.tone = "error";
      status.textContent = payload.error ?? `Request failed (${response.status})`;
      card.hidden = true;
      return;
    }
    const advice = payload as Advice;
    const dns = advice.recommended.dns;
    (el.querySelector("#dc-summary") as HTMLElement).textContent = advice.apex
      ? `${advice.domain} is a zone apex — use an A/AAAA record.`
      : `${advice.domain} can CNAME to production's Weft name.`;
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
    card.hidden = false;
    status.textContent = "Updated from POST /api/tools/domain-check";
    el.dataset.lastAdvice = JSON.stringify(advice);
  } catch (error) {
    status.dataset.tone = "error";
    status.textContent = error instanceof Error ? error.message : "Could not reach the domain API.";
    card.hidden = true;
  }
}

function boot(): void {
  const el = root();
  if (!el) return;
  const form = el.querySelector("#dc-form") as HTMLFormElement;
  const params = new URLSearchParams(location.search);
  const domain = params.get("domain");
  if (domain) {
    const field = form.elements.namedItem("domain");
    if (field && "value" in field) (field as HTMLInputElement).value = domain;
  }
  form.addEventListener("submit", (event) => {
    event.preventDefault();
    void run(el);
  });
  el.querySelector("#dc-copy")?.addEventListener("click", async () => {
    const raw = el.dataset.lastAdvice;
    if (!raw) return;
    const advice = JSON.parse(raw) as Advice;
    const dns = advice.recommended.dns;
    const text = [
      `Weft domain readiness for ${advice.domain}`,
      `DNS: ${dns.type} ${dns.name} → ${dns.value} (zone ${dns.zone})`,
      `CAA: ${advice.recommended.caa.map((c) => `${c.tag} ${c.value}`).join(", ")}`,
      advice.https,
    ].join("\n");
    await navigator.clipboard.writeText(text);
    const status = el.querySelector("#dc-status") as HTMLElement;
    status.dataset.tone = "";
    status.textContent = "Summary copied.";
  });
  if (domain) void run(el);
}

boot();
