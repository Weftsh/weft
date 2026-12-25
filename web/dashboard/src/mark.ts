// The mark of this browser's sign-in, which the control plane sets beside the session's cookie and clears with it
// (decision 0259). A script cannot read the session; the mark says whether it is still the same one, and opens nothing.

/** The mark among `cookies`, as a page served over HTTPS or not finds it; none when it was cleared or never set. */
export function markIn(cookies: string, https: boolean): string | undefined {
  const name = https ? "__Host-weft_mark=" : "weft_mark=";
  const cookie = cookies.split("; ").find((one) => one.startsWith(name));
  return cookie?.slice(name.length) || undefined;
}

/** The mark this browser has now; none where there is no browser, as while the pages are built. */
export function markNow(): string | undefined {
  return typeof document === "undefined" ? undefined : markIn(document.cookie, location.protocol === "https:");
}

/** Tells `draw` whether this browser has a mark, for a page that has just been loaded. Asked right after its first draw,
 * which is the one in the page's file and the same for everyone, as `drawWhoBefore` is. */
export function drawByMark(draw: (marked: boolean) => void): void {
  draw(markNow() !== undefined);
}
