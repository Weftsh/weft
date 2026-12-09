// The page as a browser agent reads it (decision 0165): agent-browser, and every agent that drives a browser by its
// accessibility tree, lists each control by its role and its name, and acts on the one it picks. So every control
// needs a name, two buttons that do different things need different names, and two links with one name lead to one
// place. A radio is picked within its group, as a person picks it, so its name is read with its group's. Read here
// from Chrome's own accessibility tree, over the DevTools protocol, as agent-browser reads it.

import type { Page } from "@playwright/test";

/** The roles an agent acts on. An option is picked through its list, and a menu's items through its menu. */
const CONTROLS = new Set([
  "button",
  "link",
  "textbox",
  "searchbox",
  "checkbox",
  "radio",
  "combobox",
  "switch",
  "tab",
  "slider",
  "spinbutton",
]);

interface AxValue {
  readonly value?: unknown;
}
interface AxNode {
  readonly nodeId: string;
  readonly parentId?: string;
  readonly ignored: boolean;
  readonly role?: AxValue;
  readonly name?: AxValue;
  readonly properties?: ReadonlyArray<{ readonly name: string; readonly value: AxValue }>;
}

/** One control, as an agent is shown it: its role, its name, for a link where it leads, for a radio its group. */
export interface Control {
  readonly role: string;
  readonly name: string;
  readonly url?: string;
  readonly group?: string;
}

/** Every control on the page that the accessibility tree does not leave out, in the order the tree has them. */
export async function controls(page: Page): Promise<Control[]> {
  const cdp = await page.context().newCDPSession(page);
  try {
    const { nodes } = (await cdp.send("Accessibility.getFullAXTree")) as { nodes: AxNode[] };
    const byId = new Map(nodes.map((node) => [node.nodeId, node]));
    const groupOf = (node: AxNode): string | undefined => {
      for (let up = byId.get(node.parentId ?? ""); up; up = byId.get(up.parentId ?? "")) {
        if (up.role?.value === "radiogroup") return String(up.name?.value ?? "");
      }
      return undefined;
    };
    return nodes.flatMap((node) => {
      const role = String(node.role?.value ?? "");
      if (node.ignored || !CONTROLS.has(role)) return [];
      const name = String(node.name?.value ?? "").trim();
      const url = node.properties?.find((p) => p.name === "url")?.value.value;
      const group = role === "radio" ? groupOf(node) : undefined;
      return [{ role, name, ...(typeof url === "string" ? { url } : {}), ...(group === undefined ? {} : { group }) }];
    });
  } finally {
    await cdp.detach();
  }
}

/** What an agent reading `found` could not tell apart or name, in words; nothing when it can read them all. */
export function unclear(found: readonly Control[]): string[] {
  const said: string[] = [];
  const seen = new Map<string, Control>();
  for (const control of found) {
    if (control.name === "") {
      said.push(`a ${control.role} with no name`);
      continue;
    }
    const key = `${control.group ? `${control.group}: ` : ""}${control.role} "${control.name}"`;
    const before = seen.get(key);
    if (!before) seen.set(key, control);
    else if (control.role !== "link" || before.url !== control.url) {
      const where = control.role === "link" ? ` (to ${before.url} and ${control.url})` : "";
      said.push(`two of ${key}${where}`);
    }
  }
  return [...new Set(said)];
}
