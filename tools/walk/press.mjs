// Pressing a button of the dashboard and saying what it does, by mouse or by keyboard. Every write the page then sends is
// caught in the browser, written down and answered with a refusal, so a button can be pressed again and nothing goes.
import { CP, normalise } from "./lib.mjs";
import { settled, still } from "./browser.mjs";

const BUTTONS = "button, summary, [role=button], [role=switch], input[type=checkbox], input[type=radio]";
/** Whether an element is ticked rather than pressed. */
const CHOICE = (el) => /^(checkbox|radio|switch)$/.test(el.getAttribute("role") ?? el.type);
const DIALOG = "[role=dialog], [role=alertdialog], dialog[open]";
/** What a person types into a field called `label`, so that a form can be sent. */
const typed = (label, type) => {
  if (/type (\S+) to confirm/i.test(label)) return /type (\S+) to confirm/i.exec(label)[1];
  if (type === "number") return "2";
  if (/e-?mail|address(es)? (the )?alerts/i.test(label) || type === "email") return "someone@walk.example";
  if (/repository/i.test(label)) return "acme/atelier";
  if (/domain/i.test(label)) return "pressed.walk.example.edu";
  if (/endpoint/i.test(label)) return "https://s3.walk.example.edu";
  if (/address|range|ip\b/i.test(label)) return "203.0.113.9";
  if (/branch/i.test(label)) return "second";
  return "pressed";
};
/** The buttons a person sees, each by its name and where it stands among those of that name. */
export const buttons = (page, within = "body") =>
  page.evaluate(
    ([selector, inside]) => {
      const seen = (el) => (el.checkVisibility?.({ checkOpacity: true, checkVisibilityCSS: true }) ?? true) && !el.closest("[inert]");
      const roots = [...document.querySelectorAll(inside)];
      const count = {};
      return [...document.querySelectorAll(selector)]
        .map((el, at) => ({ el, at }))
        .filter(({ el }) => seen(el) && roots.some((root) => root.contains(el)))
        .map(({ el, at }) => {
          const name = (el.getAttribute("aria-label") ?? el.labels?.[0]?.innerText ?? el.innerText ?? "").trim().replace(/\s+/g, " ") || "(no name)";
          count[name] = (count[name] ?? 0) + 1;
          return { at, name, nth: count[name], choice: /^(checkbox|radio|switch)$/.test(el.getAttribute("role") ?? el.type), off: el.disabled || el.getAttribute("aria-disabled") === "true", reachable: el.tabIndex >= 0 || el.type === "radio" || Boolean(el.closest("[role=radiogroup]")?.querySelector('[tabindex="0"]')), agent: el.closest("[data-agent-confirm]")?.getAttribute("data-agent-confirm") ?? null, row: el.closest("li[aria-label]")?.getAttribute("aria-label") ?? null };
        });
    },
    [BUTTONS, within],
  );
/** Keeps every write of `page` from the control plane, and answers the list they are put in. */
export async function caught(page) {
  const writes = [];
  await page.route(`${CP}/**`, (route) => {
    const sent = route.request();
    if (["GET", "HEAD"].includes(sent.method())) return route.continue();
    writes.push(`${sent.method()} ${new URL(sent.url()).pathname}${sent.postData() ? ` ${sent.postData()}` : ""}`);
    return route.fulfill({ status: 409, contentType: "application/json", body: JSON.stringify({ code: "conflict", message: "caught by the walk" }) });
  });
  return writes;
}
const press = async (page, button, how) => {
  const at = page.locator(BUTTONS).nth(button.at);
  if (how === "mouse") return at.click({ timeout: 5000 });
  await at.focus();
  if (!(await at.evaluate((el) => el === document.activeElement))) throw new Error("it takes no focus");
  // As a person would: Space for what is ticked, Enter for what is pressed.
  return page.keyboard.press((await at.evaluate(CHOICE)) ? "Space" : "Enter");
};
/** Fills every empty field a person sees inside `within`. */
async function fill(page, within) {
  for (const field of await page.locator(`${within} >> css=input:not([type=checkbox]):not([type=radio]):not([type=hidden]):not([type=file]), textarea`).all()) {
    if (!(await field.isVisible()) || !(await field.isEditable()) || (await field.inputValue())) continue;
    const [label, type] = await field.evaluate((el) => [el.getAttribute("aria-label") ?? el.labels?.[0]?.innerText ?? el.placeholder ?? el.name, el.type]);
    await field.fill(typed(label.replace(/\s+/g, " "), type)).catch(() => {});
  }
  for (const list of await page.locator(`${within} >> css=select`).all()) {
    if (!(await list.isVisible()) || (await list.inputValue())) continue;
    const first = await list.evaluate((el) => [...el.options].find((o) => o.value && !o.disabled)?.value);
    if (first) await list.selectOption(first).catch(() => {});
  }
}
const dialogs = async (page) => {
  for (const one of await page.locator(DIALOG).all()) if (await one.isVisible()) return one;
  return undefined;
};
const flat = (text) => text.replace(/\s+/g, " ").trim();
/** A line as a recording has it: its clock and how long ago a thing was go on by themselves, and are no news. How many
 * minutes a table of them has, and what each holds, is as the clock fell while the visitors came: `metrics` asks for those. */
export const timeless = (line) => normalise(flat(line)).replace(/^<clock>(?: [\d.,]+| <n>|(?: ms| s| %| [KMG]?B)\b| -| –){7,}$/, "<a minute's figures>");
/** What it is about, where its name says so: `Revoke tok_…` is another button for each token. */
const about = (b) => b.name.match(/\b[a-z]+_[a-z0-9]{16}\b/g)?.join(" ") ?? "";
/** What tells a button from the others of its page, whatever the clock in its name says by now. */
export const named = (b) => `${timeless(b.name)} ${about(b)} ${b.nth}`;
/** What the page says for a moment and takes back: that it copied is known from what it copied. */
const passing = (line) => /^Copied\.?$/.test(line);
/** What a page says that it did not before, a line each. */
const news = (before, after) => after.split("\n").map(timeless).filter((line, i, all) => line && !passing(line) && !before.has(line) && !(line === "<a minute's figures>" && all.indexOf(line) < i));
const lines = async (page) => (await page.locator("body").innerText()).split("\n").map(timeless);

/** Opens `at` (a page of the dashboard, or a whole address) afresh, presses `button`, and answers what came of it, in lines. */
export async function pressed(page, writes, at, button, how) {
  const open = async () => {
    // What a page remembers in the browser (a card put away, a project just deleted) is not the next button's.
    await page.evaluate(() => (localStorage.clear(), sessionStorage.clear()));
    await page.goto(new URL(at, CP).href);
    await settled(page);
    writes.length = 0;
    page.saved.length = 0;
  };
  const wait = async () => (await page.waitForTimeout(150), await still(page));
  await open();
  const there = await buttons(page);
  const now = there.find((b) => named(b) === named(button));
  if (!now) return ["is not there on a second look"];
  const [before, names] = [new Set(await lines(page)), new Set(there.map(named))];
  const from = page.url();
  try {
    // A form's own button needs its form filled in first.
    const form = await page.locator(BUTTONS).nth(now.at).evaluate((el) => (el.form && el.type === "submit" ? (el.form.setAttribute("data-walk", ""), true) : false));
    if (form) await fill(page, "form[data-walk]");
    await press(page, now, how);
  } catch (error) {
    return [`cannot be pressed: ${flat(String(error.message)).slice(0, 160)}`];
  }
  await wait();
  const said = [];
  const dialog = await dialogs(page);
  if (dialog) {
    said.push(`opens a dialog: ${flat(await dialog.innerText())}`);
    const inside = await dialog.evaluate((el) => {
      const box = el.getBoundingClientRect();
      return [el.contains(document.activeElement), box.top >= 0 && box.left >= 0 && box.right <= innerWidth + 1 && box.bottom <= innerHeight + 1];
    });
    said.push(`  the keyboard is ${inside[0] ? "in it" : "left outside it"}, and it is ${inside[1] ? "wholly on the screen" : "partly off the screen"}`);
    await page.keyboard.press("Escape");
    await wait();
    said.push(`  Escape ${(await dialogs(page)) ? "leaves it open" : "closes it"}${writes.length ? `, having sent ${writes.join("; ")}` : ""}`);
    if (await dialogs(page)) return said;
    await press(page, now, how).catch(() => {});
    await wait();
    const again = await dialogs(page);
    if (!again) return [...said, "  it does not open a second time"];
    await fill(page, DIALOG);
    const sure = (await buttons(page, DIALOG)).filter((b) => !/^(cancel|close|keep)/i.test(b.name) && !b.off).at(-1);
    if (!sure) return [...said, "  with its field filled in, nothing in it can be pressed but Cancel"];
    await press(page, sure, how);
    await wait();
    said.push(`  filled in, "${sure.name}" sends ${writes.join("; ") || "nothing"}`);
    return said;
  }
  if (page.url() !== from) said.push(`goes to ${page.url().slice(new URL(page.url()).origin.length)}`);
  const copied = await page.evaluate(() => globalThis.walkCopied);
  if (copied) said.push(`copies ${flat(copied).slice(0, 600)}`);
  if (page.saved.length) said.push(`downloads ${page.saved.join(", ")}`);
  if (writes.length) said.push(`sends ${writes.join("; ")}`);
  // The button itself, when it has another name now ("Change…" is "Done…"), comes last: it folds away what it opened.
  const opened = (await buttons(page)).filter((b) => !names.has(named(b))).sort((a, b) => (a.at === now.at) - (b.at === now.at));
  if (button.choice) said.push(`is ${await page.locator(BUTTONS).nth(now.at).evaluate((el) => (el.checked ?? el.getAttribute("aria-checked") === "true") ? "ticked" : "not ticked").catch(() => "gone")} now`);
  const now_ = await lines(page);
  const gone = [...before].filter((line) => line && !passing(line) && !now_.includes(line));
  if (gone.length) said.push(`takes away: ${gone.join(" / ").slice(0, 300)}`);
  const fresh = news(before, now_.join("\n"));
  if (fresh.length) said.push(`shows: ${fresh.join(" / ").slice(0, 900)}`);
  // What it opened: each button in it, once its fields are filled in.
  for (const next of opened.filter((b) => !b.choice).slice(0, 6)) {
    if (/^(cancel|close|copy)/i.test(next.name) || new URL(page.url()).pathname !== new URL(from).pathname) continue;
    writes.length = 0;
    await fill(page, "main form");
    const again = (await buttons(page)).find((b) => named(b) === named(next));
    if (!again) continue;
    if (again.off) {
      said.push(`  in it, "${next.name}" stays off with the fields filled in`);
      continue;
    }
    await press(page, again, how).catch((error) => said.push(`  in it, "${next.name}" cannot be pressed: ${flat(String(error.message)).slice(0, 120)}`));
    await wait();
    const asks = await dialogs(page);
    said.push(`  in it, "${next.name}" ${writes.length ? `sends ${writes.join("; ")}` : asks ? `opens a dialog: ${flat(await asks.innerText())}` : "sends nothing"}`);
    if (!asks) continue;
    // Until it has closed, a click on the next button only dismisses it.
    await page.keyboard.press("Escape");
    await wait();
  }
  return said.length ? said : ["changes nothing a person reads"];
}
/**
 * Every button of the page at `at` that `wanted` takes, by mouse and by keyboard, each way in a browser of its own that
 * `opened` makes (`{ page, writes }`): the lines to write down, and the errors the page threw.
 */
export async function every(name, at, opened, wanted = () => true) {
  const ways = await Promise.all(["mouse", "keyboard"].map(async (how) => {
    const { page, writes } = await opened();
    await page.goto(new URL(at, CP).href);
    await settled(page);
    const found = (await buttons(page)).filter((b) => b.name !== "Sign out" && wanted(b));
    const results = [];
    for (const button of found) results.push({ button, said: button.off ? ["is off"] : await pressed(page, writes, at, button, how) });
    const broken = page.met.filter((m) => /page error/.test(m));
    await page.context().close();
    return { results, broken };
  }));
  return { said: [name, ...told(ways[0].results, ways[1].results)], broken: ways.flatMap((w) => w.broken) };
}
/** The buttons in the page's order, but for rows that each are one server's, token's or webhook's: a page lists those by
 * ids made up for the run, so they come in the order of what they say. A button whose own name has no id ("Details" of a
 * server's install) is of the row it stands in, where that is named by one. */
function inOrder(results) {
  const [out, rows] = [[], new Map()];
  const end = () => (out.push(...[...rows.values()].map((row) => [normalise(JSON.stringify(row.map(({ button, said }) => [button.name, said]))), row]).sort(([a], [b]) => (a < b ? -1 : a > b ? 1 : 0)).flatMap(([, row]) => row)), rows.clear());
  for (const one of results) {
    const id = /\b(?:srv|tok|whook)_[a-z0-9]{16}\b/.exec(`${one.button.name} ${one.button.row ?? ""}`)?.[0];
    if (!id) (end(), out.push(one));
    else if (rows.has(id)) rows.get(id).push(one);
    else rows.set(id, [one]);
  }
  end();
  return out;
}
/** What came of each button by mouse, and what of it was otherwise by keyboard: `{ button, said }` each. Buttons of one name
 * are numbered as they are written down here: `nth` is the page's order, which made-up ids decide. */
export function told(mouse, keyboard) {
  const [said, count] = [[], new Map()];
  inOrder(mouse).forEach(({ button, said: by }) => {
    const other = keyboard.find((r) => named(r.button) === named(button))?.said ?? ["is not there"];
    const number = (count.get(button.name) ?? 0) + 1;
    count.set(button.name, number);
    said.push(`  "${button.name}"${number > 1 ? ` (${number})` : ""}${button.agent ? ` [a person's: ${button.agent}]` : ""}`);
    said.push(...by.map((line) => `    ${line}`));
    // How long ago a thing was is another by the time it is pressed again.
    if (normalise(other.join("\n")) === normalise(by.join("\n"))) said.push("    and the same by keyboard");
    else said.push(...other.map((line) => `    by keyboard ${line}`));
    if (!button.reachable) said.push("    Tab does not reach it");
  });
  return said;
}
