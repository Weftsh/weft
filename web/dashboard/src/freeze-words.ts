// When a project's apps freeze, in the words its Settings tab uses (decision 0051), and what the tab's choices
// send to `projects.update`. Each environment is Weft's default, always on, or a number of idle minutes; for
// production Weft's default is always on, so the tab offers the two that differ.

import type { Freeze } from "@weft/sdk";

/** "after 1 idle minute", "after 45 idle minutes". */
export function afterIdle(minutes: number): string {
  return `after ${minutes} idle minute${minutes === 1 ? "" : "s"}`;
}

/** The tab's line: "Previews freeze after 15 idle minutes; production stays on." */
export function freezes({ previews_after_minutes: previews, production_after_minutes: production }: Freeze): string {
  if (previews === undefined) {
    return production === undefined
      ? "Previews and production stay on."
      : `Previews stay on; production freezes ${afterIdle(production)}.`;
  }
  if (production === undefined) return `Previews freeze ${afterIdle(previews)}; production stays on.`;
  if (previews === production) return `Previews and production freeze ${afterIdle(previews)}.`;
  return `Previews freeze ${afterIdle(previews)}; production ${afterIdle(production)}.`;
}

/** What the tab says once a change is kept: it applies at once, unlike the root directory. */
export function savedFreeze(freeze: Freeze): string {
  const line = freezes(freeze);
  return `Saved: from now, ${line.charAt(0).toLowerCase()}${line.slice(1)}`;
}

/** Which choice a setting stands at: Weft's `default`, `never`, or `minutes` for a number of them. */
export function chosen(setting: string): "default" | "never" | "minutes" {
  return setting === "default" || setting === "never" ? setting : "minutes";
}

const FREEZE_AFTER = { value: "minutes", label: "Freeze after…" } as const;

/** Previews' choices, Weft's default first, in what it comes to on this platform. */
export function previewChoices(freeze: Freeze) {
  const weft = freeze.default_previews_after_minutes;
  return [
    { value: "default", label: `Weft's default: ${weft === undefined ? "always on" : afterIdle(weft)}` },
    { value: "never", label: "Always on" },
    FREEZE_AFTER,
  ] as const;
}

/** Production's: always on (Weft's default, and `never` reads the same), or a number of idle minutes. */
export const PRODUCTION_CHOICES = [{ value: "on", label: "Always on" }, FREEZE_AFTER] as const;

/** Production's choice as the tab shows it. */
export function productionChoice(setting: string): "on" | "minutes" {
  return chosen(setting) === "minutes" ? "minutes" : "on";
}

/**
 * What to send for production: the minutes, Weft's default when it had minutes and is now always on, or nothing
 * when it stays on as it was (so `never` set from the CLI is left as it is).
 */
export function productionChange(setting: string, choice: string, minutes: string): string | undefined {
  if (choice === "minutes") return minutes;
  return chosen(setting) === "minutes" ? "default" : undefined;
}
