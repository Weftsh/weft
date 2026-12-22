// What the tools that work in the browser alone share: nodes made from text and never from HTML, a Copy button that
// says it did, and the address's fragment, where a page keeps what a visitor typed. No request carries a fragment and
// analytics leaves it out (decision 0211).

type Child = Node | string;

/** An element of `tag` with a class (or none) holding `children`, each string as text. */
export function made<K extends keyof HTMLElementTagNameMap>(
  tag: K,
  className = "",
  ...children: Child[]
): HTMLElementTagNameMap[K] {
  const node = document.createElement(tag);
  if (className) node.className = className;
  node.append(...children);
  return node;
}

/** `text` with what stands between backticks as code. */
export function worded(text: string): Child[] {
  return text.split("`").map((part, i) => (i % 2 === 1 ? made("code", "", part) : part));
}

/** The element `id` names inside `root`: a page without it is a page this script was not written for. */
export function part<T extends HTMLElement = HTMLElement>(root: HTMLElement, id: string): T {
  const found = root.querySelector<T>(`#${id}`);
  if (!found) throw new Error(`there is no #${id} on this page`);
  return found;
}

/** Has `button` copy what `text` says at that moment, and say so on itself for two seconds. */
export function copies(button: HTMLButtonElement, text: () => string): void {
  const says = button.textContent;
  let back: number | undefined;
  button.addEventListener("click", () => {
    void navigator.clipboard
      .writeText(text())
      .then(
        () => "Copied",
        () => "Select it to copy",
      )
      .then((word) => {
        button.textContent = word;
        window.clearTimeout(back);
        back = window.setTimeout(() => (button.textContent = says), 2_000);
      });
  });
}

/** Has each sheet written into the page (`ToolSheet.astro`) copy its own text. */
export function sheets(root: HTMLElement): void {
  for (const button of root.querySelectorAll<HTMLButtonElement>("button[data-copies]")) {
    copies(button, () => part(root, button.dataset.copies ?? "").textContent ?? "");
  }
}

/** The same sheet, made here, for a tool that cannot say beforehand how many it answers with. */
export function sheet(name: string, text: string): HTMLElement {
  const button = made("button", "button-quiet tool-copy", "Copy");
  button.type = "button";
  button.setAttribute("aria-label", `Copy ${name}`);
  copies(button, () => text);
  const pre = made("pre", "", made("code", "", text));
  pre.tabIndex = 0;
  return made("div", "tool-sheet", made("div", "tool-sheet-head", made("p", "", name), button), pre);
}

/** What this page's address keeps. */
export function kept(): URLSearchParams {
  return new URLSearchParams(location.hash.slice(1));
}

/** Keeps `values` in this page's address, leaving out the empty ones. */
export function keep(values: Record<string, string>): void {
  const held = new URLSearchParams(Object.entries(values).filter(([, value]) => value !== "")).toString();
  history.replaceState(null, "", held ? `#${held}` : location.pathname + location.search);
}
