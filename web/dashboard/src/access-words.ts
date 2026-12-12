// The Access tab's rows in words: who a project's previews let in, whether share links are on, and how many bypass
// tokens open them. Production's are the CLI's (`weft access show`), so both say the same.

import type { ShareLinkRecord } from "@weft/sdk";

import { describeGrantee } from "./grantees.ts";
import { ago } from "./when.ts";

const DAY_MS = 86_400_000;

/** How a policy names "anyone with a share link"; the tab gives it a row of its own. */
export const SHARE_LINKS = "share-links";

/** Who the policy lets into previews, each in words, share links aside. */
export function previewsOpenTo(allowed: readonly string[]): readonly string[] {
  const who = allowed.filter((one) => one !== SHARE_LINKS).map(describeGrantee);
  return who.length ? who : ["Nobody but bypass tokens"];
}

/**
 * Whether `name` has a public address, as `weft access show` says it (decision 0167). A private project lets no
 * visitor in, so the rows below it say what holds once it is public again, as the CLI's do.
 */
export function reach(name: string, isPrivate: boolean): string {
  return isPrivate
    ? `Private: visitors are answered 404, and only the projects in its networks reach it, at http://${name}.internal. ` +
        "The rows below hold once it is public again."
    : `Public: visitors reach ${name} at its own address, as the rows below let them.`;
}

export function production(protect: boolean): string {
  return protect ? "Production asks for sign-in too, and lets in the same people." : "Production is public.";
}

/** Whether share links are on, and how many of the project's links still open a preview (revoked ones do not). */
export function shareLinks(on: boolean, links: readonly ShareLinkRecord[] = []): string {
  if (!on) return "Off: nobody without GitHub can open its previews.";
  const working = links.filter((link) => link.revoked_by === undefined).length;
  if (working === 1) return "On: one link opens a preview for anyone who has it, until it runs out.";
  if (working > 1) return `On: ${working} links open previews for anyone who has them, each until it runs out.`;
  return "On: a link opens a branch's preview for anyone who has it, until it runs out.";
}

/** "7 days", until `expiresAt`: read a moment after a link was made, so the day it was made counts. */
export function lasting(expiresAt: number, now = Date.now()): string {
  const days = Math.ceil(Math.max(0, expiresAt - now) / DAY_MS);
  return days === 1 ? "1 day" : `${days} days`;
}

/** One link as `weft share-links list` says it: "feature/login · made by octocat 2 hours ago · runs out in 3 days",
 * or who revoked it and when in place of when it runs out (decision 0186). Never the link itself. */
export function shareLinkLine(link: ShareLinkRecord, now = Date.now()): string {
  const made = `${link.branch} · made by ${link.made_by} ${ago(link.made_at, now)}`;
  if (link.revoked_by !== undefined) {
    const when = link.revoked_at === undefined ? "" : ` ${ago(link.revoked_at, now)}`;
    return `${made} · revoked by ${link.revoked_by}${when}`;
  }
  return `${made} · runs out in ${lasting(link.expires_at, now)}`;
}

export function bypassTokens(count: number): string {
  if (count === 0) return "None yet. CI, Playwright and agents open protected previews with one, in a header.";
  return `${count === 1 ? "One opens" : `${count} open`} protected previews from CI, Playwright or agents.`;
}
