// How a page's words stand: a header that went on to a second line, and a word run into the code or link beside it.

import type { Page } from "@playwright/test";

/** The words of each line the page's header stands on, top to bottom: one line, or a header that wrapped. */
export async function headerLines(page: Page): Promise<string[]> {
  return page.evaluate(() => {
    const header = document.querySelector("header");
    if (!header) return [];
    const words: { text: string; top: number; bottom: number }[] = [];
    const walk = document.createTreeWalker(header, NodeFilter.SHOW_TEXT);
    while (walk.nextNode()) {
      const text = (walk.currentNode.textContent ?? "").trim();
      if (!text || getComputedStyle(walk.currentNode.parentElement!).visibility === "hidden") continue;
      const range = document.createRange();
      range.selectNodeContents(walk.currentNode);
      for (const { top, bottom, width } of range.getClientRects()) if (width > 1) words.push({ text, top, bottom });
    }
    const lines: { text: string[]; bottom: number }[] = [];
    for (const { text, top, bottom } of words.sort((a, b) => a.top - b.top)) {
      const line = lines.at(-1);
      // Letters of two sizes on one line overlap by most of their height; two lines of words by none, or a hair.
      if (line && top < line.bottom - 2) {
        line.text.push(text);
        line.bottom = Math.max(line.bottom, bottom);
      } else lines.push({ text: [text], bottom });
    }
    return lines.map((line) => line.text.join(" "));
  });
}

/**
 * Each place a word or its closing mark runs into a code, link or emphasis beside it: "on Weft's" and `PORT` set as
 * "on Weft'sPORT", which is what a space lost between the source and the page looks like. A plural's "s" after a name
 * in code is meant ("the `ARG`s"), and so is what opens or joins: a bracket, a quote, a slash, a dash.
 */
export async function runTogether(page: Page): Promise<string[]> {
  return page.evaluate(() => {
    const MARKED = "a, code, em, strong, b, i, kbd";
    const ENDS = /[\p{L}\p{N}.,;:!?)\]}%’”]$/u;
    const STARTS = /^[\p{L}\p{N}([{“‘]/u;
    const inline = (el: Element) => getComputedStyle(el).display === "inline";
    /** The elements between a text and `top`, or nothing when one of them is a box of its own. */
    const upTo = (node: Node, top: Node) => {
      const passed: Element[] = [];
      for (let el = node.parentElement; el && el !== top; el = el.parentElement) {
        if (!inline(el)) return undefined;
        passed.push(el);
      }
      return passed;
    };
    const found: string[] = [];
    const walk = document.createTreeWalker(document.body, NodeFilter.SHOW_TEXT | NodeFilter.SHOW_ELEMENT);
    let before: Text | undefined;
    while (walk.nextNode()) {
      const node = walk.currentNode;
      if (!(node instanceof Text)) {
        // A picture, a field or a line break between two words is what parts them.
        if ((node as Element).matches("br, img, svg, input, select, textarea, button, script, style"))
          before = undefined;
        continue;
      }
      if (!node.data) continue;
      const last = before;
      before = node;
      if (!last || !node.parentElement?.checkVisibility() || node.parentElement.closest("pre, svg, script, style"))
        continue;
      const range = document.createRange();
      range.setStart(last, 0);
      range.setEnd(node, node.length);
      const top = range.commonAncestorContainer;
      // Whitespace between the items of a row draws nothing: its gap is what parts them.
      if (/flex|grid/.test(getComputedStyle(top as Element).display)) continue;
      const passed = [upTo(last, top), upTo(node, top)];
      if (!passed.every(Boolean) || !passed.flat().some((el) => el?.matches(MARKED))) continue;
      if (!ENDS.test(last.data) || !STARTS.test(node.data) || /^s\b/.test(node.data)) continue;
      found.push(`${last.data.trim().slice(-30)}${node.data.trim().slice(0, 30)}`);
    }
    return found;
  });
}
