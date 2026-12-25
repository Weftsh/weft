// The storage every tab of this browser shares. By itself, because every page asks for it (`kept.ts`).

/** Missing where there is no browser, as while the pages are built, and where the browser refuses it. */
export function browserStorage(): Storage | undefined {
  if (typeof window === "undefined") return undefined;
  try {
    return window.localStorage;
  } catch {
    return undefined;
  }
}
