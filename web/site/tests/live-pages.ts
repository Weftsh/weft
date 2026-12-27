// The pages the look at what is deployed is tried on (steps/live.ts): some with a fault it is there to name, some with
// none.

/** Every fault a page can have and still answer 200. */
export const BROKEN = `<!doctype html><title>Broken</title><meta name="viewport" content="width=device-width">
<header style="display:flex;flex-wrap:wrap"><a href="/">Weft</a><a href="/" style="width:100%">Deploy</a></header>
<main><p style="width:1500px">It listens on Weft's<code>PORT</code>.</p><button>Send</button>
<a class="btn" style="display:block;width:300px">Copy</a></main>
<script src="/gone.js"></script><script>console.error("said so"); throw new Error("fell over");</script>`;

/** The dashboard signed out, with none: what it asks first is refused, as it should be. */
export const DASHBOARD = `<!doctype html><title>Weft</title><meta name="viewport" content="width=device-width">
<header style="display:flex;gap:20px"><a href="/">Weft</a><a href="/">Docs</a></header>
<main><p>Sign in with <code>GitHub</code>.</p>
<button style="font:inherit;border:1px solid;border-radius:8px;padding:8px;background:#fff">Sign in</button></main>
<script>fetch("/v1/me"); fetch("/v1/projects"); fetch("/v1/servers");</script>`;

/** A page with no fault, which asks nothing. */
export const PLAIN = DASHBOARD.replace(/<script>.*<\/script>/, "");

/** A tool's page, which asks its API as it opens, naming itself as the site's own widgets do. */
export const TOOL = `${PLAIN}<script>fetch("/api/tools/vps-size?source=web-widget", { method: "POST", body: "{}",
  headers: { "content-type": "application/json", "x-weft-tool-source": "web-widget" } });</script>`;

/** A page that is given no frame after its first: whatever waits for one waits for ever. */
export const STUCK = `${PLAIN}<script>requestAnimationFrame = () => 0</script>`;

/** What is asked for here gets no answer, for as long as the look waits. */
export const SILENT = "/never-answered";

/** A page that answers, and that Chrome gives no picture of: a picture waits for the fonts, and one never comes. */
export const NO_PICTURE = `${PLAIN}<script>scrollTo = () => {
  const late = new FontFace("Late", "url(${SILENT})");
  document.fonts.add(late);
  late.load();
};</script>`;

/** A page that never finishes loading: an image in it never comes. */
export const UNFINISHED = `${PLAIN}<img src="${SILENT}" alt="">`;
