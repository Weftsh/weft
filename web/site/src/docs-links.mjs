// Where a link in docs/*.md leads once weft.sh serves the guides (decision 0104): a guide the site renders goes to
// its page here, the README to /docs (which starts a reader as it does), the agent skill and reference to their
// Markdown here, and anything else in the repository to it on GitHub, so the guides keep the relative links that work where they are kept and read on GitHub.
// One function for the pages (src/components/DocBody.astro) and for the Markdown the site serves.

const REPO = "https://github.com/weftsh/weft";

/** The guides weft.sh renders: their file in docs/, and the page each is at. @type {Record<string, string>} */
export const GUIDES = {
  "quick-start.md": "/docs/quick-start",
  "guide.md": "/docs/guide",
  "self-hosting.md": "/docs/self-hosting",
};

/** Files outside docs/ that weft.sh serves, or says, itself, by their path from docs/. @type {Record<string, string>} */
const SERVED = {
  "../README.md": "/docs",
  "../skills/weft/SKILL.md": "/docs/agents.md",
  "../skills/weft/reference.md": "/docs/reference.md",
};

/**
 * Where `href`, written in a file in docs/, leads on weft.sh; `markdown` sends a guide to its Markdown.
 * @param {string} href
 * @param {boolean} [markdown]
 * @returns {string}
 */
export function docHref(href, markdown = false) {
  if (/^([a-z][a-z0-9+.-]*:|#|\/)/i.test(href)) return href;
  const at = href.indexOf("#");
  const [path, hash] = at < 0 ? [href, ""] : [href.slice(0, at), href.slice(at)];
  const guide = GUIDES[path];
  if (guide) return `${guide}${markdown ? ".md" : ""}${hash}`;
  const served = SERVED[path];
  if (served) return served + hash;
  return new URL(href, `${REPO}/blob/main/docs/`).toString();
}

/**
 * A guide's Markdown with each link's target where it leads on weft.sh.
 * @param {string} markdown
 * @returns {string}
 */
export const docLinks = (markdown) => markdown.replace(/\]\(([^)\s]+)\)/g, (_, href) => `](${docHref(href, true)})`);

/**
 * A rendered guide's HTML with each link where it leads on weft.sh (every `href` the Markdown renderer wrote, always
 * in double quotes), and each block of code one a keyboard can reach, since a long line scrolls it sideways.
 * @param {string} html
 * @returns {string}
 */
export const docHtml = (html) =>
  html.replace(/ href="([^"]*)"/g, (_, href) => ` href="${docHref(href)}"`).replaceAll("<pre>", '<pre tabindex="0">');
