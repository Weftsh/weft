// Where a visitor first came from, kept for 90 days so that a sign-in days later still says it (decision 0028), and
// how all that a visit leaves in the browser is taken away again for a visitor who may not be joined to their sign-in.

export type Source = Record<string, string>;

const UTM = ["utm_source", "utm_medium", "utm_campaign", "utm_term", "utm_content"];
const KEPT = "weft:first-touch";
/** How long a source is kept, in days: `cargo xtask check` holds the privacy page to it. */
const KEPT_DAYS: number = 90;
const DAY = 24 * 60 * 60 * 1000;

/** The browser's storage, asked for each time: a browser that refuses it throws at the asking. */
export type Store = () => Pick<Storage, "getItem" | "setItem" | "removeItem">;

/** The UTM parameters in a page's own address. */
export function campaign(query: string): Source {
  const here = new URLSearchParams(query);
  return Object.fromEntries(UTM.map((key) => [key, here.get(key) ?? ""]).filter(([, value]) => value));
}

/** The first UTM parameters and outside `referrer` seen in the last 90 days. A visit with UTM parameters of its own
 *  takes the place of all that was kept, so two campaigns are never mixed; no other visit changes it or its time. */
export function firstTouch(query: string, referrer: string, store: Store, now: number): Source {
  const own = campaign(query);
  const kept = Object.keys(own).length === 0 && read(store, now);
  if (kept) return kept;
  const source = referrer ? { ...own, ref: referrer } : own;
  if (Object.keys(source).length > 0) {
    try {
      store().setItem(KEPT, JSON.stringify({ at: now, source }));
    } catch {
      // Storage refused: the links still carry what this page knows.
    }
  }
  return source;
}

/** The source that is kept, unless its 90 days are over or it is nothing this wrote: that is removed. */
function read(store: Store, now: number): Source | undefined {
  try {
    const text = store().getItem(KEPT);
    if (text === null) return undefined;
    const source = whole(text, now);
    if (!source) store().removeItem(KEPT);
    return source;
  } catch {
    return undefined;
  }
}

function whole(text: string, now: number): Source | undefined {
  let held: { at?: unknown; source?: unknown } | null;
  try {
    held = JSON.parse(text) as typeof held;
  } catch {
    return undefined;
  }
  // A time still to come was written by a clock since put right: nothing says how old it is.
  if (typeof held?.at !== "number" || held.at > now || now - held.at >= KEPT_DAYS * DAY) return undefined;
  return typeof held.source === "object" && held.source ? (held.source as Source) : undefined;
}

/** Takes away what earlier visits left: the source, and all that PostHog keeps, whose names start with `ph_`. */
export function forget(stores: (() => Storage)[], page: { cookie: string }, host: string): void {
  for (const store of stores) {
    try {
      const held = store();
      for (const name of Object.keys(held)) if (name === KEPT || name.startsWith("ph_")) held.removeItem(name);
    } catch {
      // Storage refused: nothing was left there.
    }
  }
  // PostHog sets its cookie for the whole domain (`.weft.sh`), where expiring the host's own leaves it.
  const labels = host.split(".");
  const domains = labels.slice(0, -1).map((_, at) => `;domain=.${labels.slice(at).join(".")}`);
  for (const cookie of page.cookie.split(";")) {
    const name = cookie.split("=")[0]?.trim() ?? "";
    if (!name.startsWith("ph_")) continue;
    for (const domain of ["", ...domains]) page.cookie = `${name}=;path=/;max-age=0${domain}`;
  }
}
