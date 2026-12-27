// How much one scenario may open. All its pages share one limit of 30 s, so one that goes through every page passes on
// a quiet machine and goes red on a busy one, on a pull request that changed nothing here (issue 1358: three times, and
// each was cut into parts). How long it took is as much the machine's doing (near-limit.ts only names it); how many
// pages it loads is the same everywhere, so that is what is refused. The fixture `opened` (steps/fixtures.ts) counts.

/** Above every scenario of 26 December 2026 but the four kinds that went through all pages: those loaded 19 to 32. */
export const PAGES_AT_MOST = 18;
/** The settings page's scenario went red with eight; no other ran it more than four times. */
export const AXE_AT_MOST = 6;

/** A scenario that may load more pages, by its title or its outline's, as the feature has it. */
export interface Listed {
  readonly title: string;
  readonly pages: number;
  readonly why: string;
}

/** This only gets shorter: a scenario that would be new here is cut instead. */
export const LISTED: readonly Listed[] = [
  {
    title:
      "No tab jumps when its code and answers come after the project, the <first> first, at <width> by <height> pixels",
    pages: 19,
    why: "eight of them are the blank page it leaves for before each tab",
  },
];

/** What a scenario did: `titles` are its own and those it stands under, `passed` whether it ran to its end. */
export interface Did {
  readonly titles: readonly string[];
  readonly pages: number;
  readonly axe: number;
  readonly passed: boolean;
}

/** Why a scenario that did this is refused, if it is. */
export function refusal({ titles, pages, axe, passed }: Did, listed: readonly Listed[] = LISTED): string | undefined {
  const name = `"${titles.at(-1)}"`;
  const place = listed.find(({ title }) => titles.includes(title));
  const most = place?.pages ?? PAGES_AT_MOST;
  const over = [
    ...(pages > most ? [`loads ${pages} pages, and ${most} is the most it may`] : []),
    ...(axe > AXE_AT_MOST ? [`runs axe ${axe} times, and ${AXE_AT_MOST} is the most it may`] : []),
  ];
  if (over.length > 0) {
    return (
      `${name} ${over.join("; it ")}. All of it shares one limit of 30 s, and a busy machine takes three times as long. ` +
      "Cut it: a scenario each for the pages, a project's tabs and the team's, as in " +
      "specs/features/dashboard/page-reads.feature; no wider limit and no retry."
    );
  }
  if (place && passed && pages <= PAGES_AT_MOST) {
    return `${name} loads ${pages} pages, which every scenario may: take it off LISTED in tests/pages-opened.ts.`;
  }
  return undefined;
}
