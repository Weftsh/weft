// The word the list of projects says once of a project just deleted from its Settings tab. It is handed over in the
// tab's own storage, which only the dashboard writes: in the address, any link could have said it.

const KEY = "weft:just-deleted";

export interface Deleted {
  readonly name: string;
  /** Its custom domains, whose DNS records still point at the team's servers. */
  readonly domains: readonly string[];
}

/** What `weft projects delete` says: a line for each domain whose record is to be removed by hand. */
export function deletedWords({ name, domains }: Deleted): string {
  const left = domains.map((domain) => `${domain} pointed at it: remove its DNS record.`);
  const gone = `Deleted ${name}. Its deployments, variables and domains are gone, its apps stop within seconds, and its servers get their memory back. Builds, caches and files it kept in a bucket of the team's own stay there.`;
  return [gone, ...left].join("\n");
}

/** Keeps it for the next page this tab opens. A browser that keeps nothing opens the list with no word of it. */
export function leaveDeleted(storage: Pick<Storage, "setItem"> | undefined, { name, domains }: Deleted): void {
  try {
    storage?.setItem(KEY, JSON.stringify({ name, domains }));
  } catch {
    // Full, or turned off.
  }
}

/** Takes it, so it is said once. */
export function takeDeleted(storage: Pick<Storage, "getItem" | "removeItem"> | undefined): Deleted | undefined {
  try {
    const kept = storage?.getItem(KEY);
    if (!kept) return undefined;
    storage?.removeItem(KEY);
    return JSON.parse(kept) as Deleted;
  } catch {
    return undefined;
  }
}

/** The tab's own storage, gone when it is closed. */
export function tabStorage(): Storage | undefined {
  if (typeof window === "undefined") return undefined;
  try {
    return window.sessionStorage;
  } catch {
    return undefined;
  }
}
