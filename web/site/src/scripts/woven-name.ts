// How the name at the end of a page moves (`WovenName.astro`). The page is served with it whole. If it is off screen as
// this starts, it is bare warp until a visitor comes to it, and then its rows shuttle in, once. After that its threads
// part a little under the pointer or a finger. A canvas over the picture draws the same shapes while something moves,
// and is taken away when all is at rest, so a page nobody touches costs nothing, and nothing is drawn off screen.

/** A stretch of thread: where it starts, in threads, and how long it is. */
type Run = readonly [x: number, y: number, length: number];

interface Strand {
  runs: Run[];
  color: string;
  opacity: number;
}

interface Cloth {
  columns: number;
  height: number;
  rows: number;
  /** The warp's loose ends, above the word. */
  ends: Strand[];
  warp: Strand[];
  weft: Strand[];
  over: Strand;
}

/** How the threads part: around where, how far away that is felt and how far they go, all in threads. */
interface Parting {
  x: number;
  y: number;
  radius: number;
  push: number;
}

const WEAVES_MS = 1800;
/** Of that time, how long one row takes, and when the last (the top one) starts. */
const ROW = 0.45;
const LAST_START = 0.55;
const SEEN = 0.35;
/** The threads' widths, as `styles/footer.css` has them. */
const BARE = 0.43;
const WARP = 0.54;
const END = 0.36;
const WEFT = 0.86;
/** In pixels. */
const POINTER = { radius: 130, push: 11 };
const FINGER = { radius: 90, push: 8 };
/** How fast the threads follow the pointer: all but closed 0.3 s after it leaves. */
const FOLLOWS_MS = 80;

function read(svg: SVGSVGElement): Cloth {
  const strands = (selector: string) =>
    [...svg.querySelectorAll<SVGPathElement>(selector)].map((path) => {
      const style = getComputedStyle(path);
      const runs = [...(path.getAttribute("d") ?? "").matchAll(/M([\d.]+) ([\d.]+)[hv]([\d.]+)/g)].map(
        ([, x, y, length]): Run => [Number(x), Number(y), Number(length)],
      );
      return { runs, color: style.stroke, opacity: Number(style.opacity) };
    });
  const { width, height } = svg.viewBox.baseVal;
  const warp = strands(".warp");
  // The warp lies over the weft in every other cell, as the picture draws it a second time, dashed.
  const over = [...svg.querySelectorAll<SVGUseElement>(".over")].flatMap((use, late) =>
    strands(use.getAttribute("href") ?? "").flatMap(({ runs }) =>
      runs.flatMap(([x, y, length]) =>
        Array.from({ length: Math.ceil((length - late) / 2) }, (_, i): Run => [x, y + late + 2 * i, 1]),
      ),
    ),
  );
  return {
    columns: width,
    height,
    rows: Number(svg.dataset.rows),
    ends: strands(".end"),
    warp,
    weft: strands(".weft"),
    over: { runs: over, color: warp[0]?.color ?? "", opacity: 1 },
  };
}

/** How much of row `y` its thread has crossed: the bottom row first, each slow at both ends. */
function crossed(cloth: Cloth, y: number, progress: number): number {
  const below = cloth.height - Math.ceil(y);
  const t = Math.min(1, Math.max(0, (progress - (LAST_START * below) / cloth.rows) / ROW));
  return t * t * (3 - 2 * t);
}

function draw(context: CanvasRenderingContext2D, cloth: Cloth, progress: number, parting: Parting | undefined) {
  const lay = (x: number, y: number, length: number, thick: number, upright: boolean) => {
    const [width, height] = upright ? [thick, length] : [length, thick];
    const [left, top] = upright ? [x - thick / 2, y] : [x, y - thick / 2];
    if (!parting || !near(parting, left, top, width, height)) return context.fillRect(left, top, width, height);
    for (let at = 0; at < length; at++) {
      // Each piece runs on under the next, or the ground shows between them; not where what shows through would add up.
      const piece = Math.min(context.globalAlpha === 1 ? 1.1 : 1, length - at);
      const [cx, cy] = upright ? [x, y + at + 0.5] : [x + at + 0.5, y];
      const away = Math.hypot(cx - parting.x, cy - parting.y);
      const close = Math.max(0, 1 - away / parting.radius);
      const moved = away === 0 ? 0 : (parting.push * close * close * (3 - 2 * close)) / away;
      if (upright) context.fillRect(left + (cx - parting.x) * moved, top + at, width, piece);
      else context.fillRect(left + at, top + (cy - parting.y) * moved, piece, height);
    }
  };
  // Even rows, counted from the top, are thrown from the left and odd ones from the right.
  const top = cloth.height - cloth.rows;
  const thrown = (y: number): [number, number] => {
    const far = crossed(cloth, y, progress) * cloth.columns;
    return (Math.floor(y) - top) % 2 === 0 ? [0, far] : [cloth.columns - far, cloth.columns];
  };
  const reach = Array.from({ length: cloth.height }, (_, row) => thrown(row + 0.5));

  context.clearRect(0, 0, cloth.columns, cloth.height);
  const paint = (strands: Strand[], each: (run: Run) => void) => {
    for (const { runs, color, opacity } of strands) {
      context.fillStyle = color;
      context.globalAlpha = opacity;
      runs.forEach(each);
    }
  };
  paint(cloth.ends, ([x, y, length]) => lay(x, y, length, END, true));
  paint(cloth.warp, ([x, y, length]) => lay(x, y, length, BARE + (WARP - BARE) * progress, true));
  paint(cloth.weft, ([x, y, length]) => {
    const [from, to] = reach[Math.floor(y)] ?? [0, 0];
    const start = Math.max(x, from);
    const end = Math.min(x + length, to);
    if (end > start) lay(start, y, end - start, WEFT, false);
  });
  paint([cloth.over], ([x, y, length]) => {
    const [from, to] = reach[y] ?? [0, 0];
    if (x > from && x < to) lay(x, y, length, WARP, true);
  });
}

function near({ x, y, radius }: Parting, left: number, top: number, width: number, height: number): boolean {
  const dx = Math.max(left - x, 0, x - left - width);
  const dy = Math.max(top - y, 0, y - top - height);
  return dx * dx + dy * dy < radius * radius;
}

function move(name: HTMLElement) {
  const still = matchMedia("(prefers-reduced-motion: reduce)");
  let drawing: { canvas: HTMLCanvasElement; context: CanvasRenderingContext2D; cloth: Cloth; width: number } | null =
    null;
  let frame = 0;
  let last = 0;
  /** When the rows began to shuttle in. */
  let began: number | undefined;
  let hand: { x: number; y: number; radius: number; push: number } | undefined;
  let there = false;
  let strength = 0;

  function begin() {
    const svg = [...name.querySelectorAll("svg")].find((each) => each.clientWidth > 0);
    if (!svg || drawing) return;
    const canvas = document.createElement("canvas");
    const context = canvas.getContext("2d");
    if (!context) return;
    const cloth = read(svg);
    const { width, height } = svg.getBoundingClientRect();
    const sharp = Math.min(2, devicePixelRatio);
    canvas.width = Math.round(width * sharp);
    canvas.height = Math.round(height * sharp);
    context.scale(canvas.width / cloth.columns, canvas.height / cloth.height);
    drawing = { canvas, context, cloth, width: name.clientWidth };
    name.append(canvas);
    last = performance.now();
    tick(last);
    name.classList.add("moving");
  }

  /** At rest: the picture itself again, whole unless its rows never began to come in. */
  function rest() {
    cancelAnimationFrame(frame);
    if (began !== undefined) name.classList.remove("bare");
    began = undefined;
    frame = 0;
    there = false;
    strength = 0;
    drawing?.canvas.remove();
    drawing = null;
    name.classList.remove("moving");
  }

  function tick(now: number) {
    frame = 0;
    if (!drawing) return;
    const { context, cloth, width } = drawing;
    const thread = width / cloth.columns;
    let progress = name.classList.contains("bare") ? 0 : 1;
    if (began !== undefined) {
      progress = Math.min(1, Math.max(0, (now - began) / WEAVES_MS));
      if (progress === 1) {
        began = undefined;
        name.classList.remove("bare");
      }
    }
    const goal = there ? 1 : 0;
    strength += (goal - strength) * (1 - Math.exp(-Math.max(0, now - last) / FOLLOWS_MS));
    if (Math.abs(goal - strength) < 0.02) strength = goal;
    last = now;
    const parting = hand &&
      strength > 0 && {
        x: hand.x / thread,
        y: hand.y / thread,
        radius: hand.radius / thread,
        push: (hand.push * strength) / thread,
      };
    draw(context, cloth, progress, parting || undefined);
    if (began !== undefined || strength !== goal) frame = requestAnimationFrame(tick);
    else if (!there) rest();
  }

  function part(at: { clientX: number; clientY: number }, by: typeof POINTER) {
    if (still.matches) return;
    const box = name.getBoundingClientRect();
    hand = { x: at.clientX - box.left, y: at.clientY - box.top, ...by };
    there = true;
    if (!drawing) begin();
    else if (!frame) {
      last = performance.now();
      frame = requestAnimationFrame(tick);
    }
  }

  function close() {
    there = false;
    if (!drawing || frame) return;
    last = performance.now();
    frame = requestAnimationFrame(tick);
  }

  let met = false;
  new IntersectionObserver(
    (entries) => {
      const seen = entries.at(-1);
      if (!seen) return;
      // A name already on screen stays as it is: a woven one must never come undone before somebody's eyes.
      if (!met && !seen.isIntersecting && !still.matches) name.classList.add("bare");
      met = true;
      if (!seen.isIntersecting) rest();
      else if (seen.intersectionRatio >= SEEN && began === undefined && name.classList.contains("bare")) {
        if (still.matches) return name.classList.remove("bare");
        began = performance.now();
        if (!drawing) begin();
        else if (!frame) frame = requestAnimationFrame(tick);
      }
    },
    { threshold: [0, SEEN] },
  ).observe(name);

  name.addEventListener("pointermove", (event) => {
    if (event.pointerType !== "touch") part(event, POINTER);
  });
  name.addEventListener("pointerleave", close);
  // Touch events, not pointer events: those end as the page starts to scroll. Passive, so they never hold it up.
  for (const event of ["touchstart", "touchmove"] as const) {
    name.addEventListener(event, ({ touches }) => touches[0] && part(touches[0], FINGER), { passive: true });
  }
  name.addEventListener("touchend", close);
  name.addEventListener("touchcancel", close);
  // Its own width, not the window's size: a phone's address bar slides away as a visitor comes to the end of a page.
  new ResizeObserver(() => {
    if (drawing && name.clientWidth !== drawing.width) rest();
  }).observe(name);
}

const wovenName = document.querySelector<HTMLElement>(".woven-name");
if (wovenName) move(wovenName);
