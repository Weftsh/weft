// The first lines the Logs tab reads, for the tab and for its page's preload alike, so that both make the same read.

/** The newest lines the page starts with. */
export function firstLines(name: string): { name: string; lines: string } {
  return { name, lines: "200" };
}
