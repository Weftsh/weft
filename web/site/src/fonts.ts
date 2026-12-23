// What a page is set in when the web fonts are not there for its first paint, which `font-display: optional` then never
// swaps in (decision 0010): fonts the visitor already has, each sized to take the web font's own room, so no line
// breaks elsewhere, the header stays on one line, and a heading keeps its shape.
//
// `size` is measured, not guessed: Chrome's `measureText` over every word of the built pages set in that font (110,000
// letters of the sans, 2,400 of the serif), the web font's width over the local one's. Georgia was measured as Gelasio
// and Times and Arial as Liberation, which are drawn to the same widths. Measure again when a web font changes; the
// guardrails (specs/features/site/guardrails.feature) hold the room both take to within two in a hundred.

/** The part of the em above and below the line in each web font, from its own tables; neither asks for a gap. */
const NEWSREADER = { above: 73.5, below: 26.5 };
const SCHIBSTED = { above: 97.7, below: 25.8 };

/** The letters the web fonts hold: an arrow comes from the visitor's own font either way. */
const LETTERS = "U+0-FF,U+2000-206F";

const standIn = (
  family: string,
  weight: number,
  size: number,
  { above, below }: { above: number; below: number },
  local: string[],
  style = "normal",
) =>
  `@font-face{font-family:"${family}";font-style:${style};font-weight:${weight};` +
  `src:${local.map((name) => `local("${name}")`).join(",")};unicode-range:${LETTERS};size-adjust:${size}%;` +
  `ascent-override:${((above * 100) / size).toFixed(2)}%;descent-override:${((below * 100) / size).toFixed(2)}%;` +
  `line-gap-override:0%}`;

/** The stand-ins, in the order `--serif` and `--sans` (styles/site.css) name them after each web font. */
export const STAND_INS = [
  standIn("Newsreader Georgia", 400, 95.97, NEWSREADER, ["Georgia", "Gelasio"]),
  standIn("Newsreader Georgia", 400, 89.32, NEWSREADER, ["Georgia Italic", "Gelasio Italic"], "italic"),
  standIn("Newsreader Times", 400, 104.71, NEWSREADER, ["Times New Roman", "Liberation Serif", "Tinos"]),
  standIn(
    "Newsreader Times",
    400,
    99.81,
    NEWSREADER,
    ["Times New Roman Italic", "Liberation Serif Italic", "Tinos Italic"],
    "italic",
  ),
  standIn("Newsreader Noto", 400, 89.13, NEWSREADER, ["Noto Serif", "Noto Serif Regular"]),
  standIn("Newsreader Noto", 400, 86.85, NEWSREADER, ["Noto Serif Italic"], "italic"),
  standIn("Schibsted Arial", 400, 103.92, SCHIBSTED, ["Arial", "Liberation Sans", "Arimo"]),
  standIn("Schibsted Arial", 500, 105.59, SCHIBSTED, ["Arial", "Liberation Sans", "Arimo"]),
  standIn("Schibsted Roboto", 400, 104.49, SCHIBSTED, ["Roboto", "Roboto Regular"]),
  standIn("Schibsted Roboto", 500, 105.32, SCHIBSTED, ["Roboto Medium"]),
].join("");
