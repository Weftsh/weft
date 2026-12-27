/**
 * What every Chrome the scenarios run in is started with. Without the second, Chrome may hang when `setViewportSize`
 * comes at the wrong moment: it begins a page's next frame before the last one is shown, and then waits for itself
 * (docs/solutions/chrome-page-answers-nothing.md). A phone or a small machine never begins one early either.
 */
export const CHROME_ARGS = ["--no-sandbox", "--disable-main-frame-before-activation"];
