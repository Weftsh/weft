// The dashboard's forms as a person uses them: the ones behind a button, and the dialogs that ask for a name first.
import { check, write } from "./lib.mjs";

/** Opens a form behind its button, again if it opened by itself just as it was pressed. */
export async function reveal(page, name) {
  const button = page.getByRole("button", { name, exact: true });
  await button.waitFor();
  for (let i = 0; i < 6; i += 1) {
    if ((await button.getAttribute("aria-expanded")) !== "false") return;
    await button.click();
    await page.waitForTimeout(300);
  }
}
/** Opens the dialog that asks whether something is to go. */
export async function asked(page, verb, subject) {
  await page.getByRole("button", { name: `${verb} ${subject}`, exact: true }).first().click();
  const dialog = page.getByRole("alertdialog");
  await dialog.waitFor();
  return dialog;
}
/** Types what is about to go and presses the button that takes it away. */
export async function removing(page, verb, subject, sure = `${verb} ${subject}`) {
  const dialog = await asked(page, verb, subject);
  const button = dialog.getByRole("button", { name: sure, exact: true });
  check(await button.isDisabled(), `"${verb} ${subject}" is open before its name is typed`);
  write(`(browser) the dialog says: ${(await dialog.innerText()).replace(/\s+/g, " ")}`);
  await dialog.getByLabel(`Type ${subject} to confirm`).fill(subject);
  await button.click();
  await dialog.waitFor({ state: "detached" });
}
