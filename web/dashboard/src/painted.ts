// What waits until a page just loaded has what an earlier visit left on the screen (decision 0042, "Fast by
// construction"): its reads and the code of its later parts take some 10 ms to send for, and React does that between
// drawing the answers and the browser painting them. Where nothing kept is drawn there is nothing to wait for.

/** The longest a frame is waited for: a tab nobody looks at has none coming. */
const NO_FRAME_MS = 100;

let painting: Promise<void> | undefined;

/** Has a page just loaded draw what was kept, which the browser paints in its next frame. */
export function paints(draw: () => void): void {
  draw();
  painting = new Promise<void>((done) => {
    // A frame's callbacks run before it is painted, and a timer set in one of them after.
    requestAnimationFrame(() => setTimeout(done, 0));
    setTimeout(done, NO_FRAME_MS);
  }).then(() => {
    painting = undefined;
  });
}

/** What `then` gives, once what was kept is on the screen: called at once where none is on its way there. */
export function oncePainted<T>(then: () => Promise<T>): Promise<T> {
  return painting ? painting.then(then) : then();
}
