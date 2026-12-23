// The mail the control plane sent through the SMTP stand-in, read as its reader would.
import fs from "node:fs";
import { E, ask, check, equal, until, write, CP } from "./lib.mjs";

const decode = (head, body) => {
  if (/content-transfer-encoding:\s*quoted-printable/i.test(head)) {
    return Buffer.from(body.replace(/=\r?\n/g, "").replace(/=([0-9A-F]{2})/g, (_, h) => String.fromCharCode(parseInt(h, 16))), "latin1").toString("utf8");
  }
  if (/content-transfer-encoding:\s*base64/i.test(head)) return Buffer.from(body, "base64").toString("utf8");
  return body;
};
/** Every mail to `address`, oldest first: its subject and its text. */
export function mails(address) {
  const folder = `${E}/mail`;
  if (!fs.existsSync(folder)) return [];
  return fs
    .readdirSync(folder)
    .filter((n) => n.endsWith(".eml"))
    .sort((a, b) => parseInt(a) - parseInt(b))
    .map((n) => fs.readFileSync(`${folder}/${n}`, "utf8"))
    .map((raw) => {
      const [head, ...rest] = raw.split(/\r?\n\r?\n/);
      const subject = /^subject:\s*((?:.*)(?:\r?\n[ \t].*)*)/im.exec(head)?.[1].replace(/\r?\n[ \t]+/g, " ") ?? "";
      return { to: /^to:\s*(.*)$/im.exec(head)?.[1].trim() ?? "", subject, text: decode(head, rest.join("\n\n")).trim() };
    })
    .filter((m) => m.to.includes(address));
}
/** Waits for a mail to `address` that `held` wants, and writes it down. */
export async function mail(address, held, { timeout = 60_000 } = {}) {
  const found = await until(`a mail to ${address}`, async () => mails(address).find(held), { timeout });
  write(`mail to ${address}: ${found.subject}\n${found.text.split("\n").map((l) => (l.trim() ? `  ${l}` : "")).join("\n")}`);
  return found;
}
/** Opens the mail's link as a person does, and presses Confirm. */
export async function confirm(address) {
  const sent = await mail(address, (m) => /confirm/i.test(m.subject + m.text));
  const link = new URL(/https?:\/\/\S+\/alerts\/confirm\?\S+/.exec(sent.text)[0]);
  const page = await ask(`${CP}${link.pathname}${link.search}`);
  equal(page.status, 200, "the page the mail leads to");
  const token = /name="token"\s+value="([^"]+)"/.exec(page.text)?.[1];
  check(token, "the page has no Confirm button");
  const pressed = await ask(`${CP}/alerts/confirm`, { method: "POST", body: `token=${encodeURIComponent(token)}`, headers: { "content-type": "application/x-www-form-urlencoded" } });
  equal(pressed.status, 200, "pressing Confirm");
}
