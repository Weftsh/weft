// The bill calculator: what a visitor runs in, a month of it on four sides out. All of it in this page.

import { COLUMNS, LOADS, monthlyBill, MOST, type Bill, type Load } from "../tools/paas-bill/calculate.ts";
import { copies, keep, kept, made, part } from "./tool-parts.ts";

const NAMES = { railway: "Railway", render: "Render", heroku: "Heroku", weft: "Weft" } as const;

/** Whole dollars as they are, and cents where there are any. */
function dollars(usd: number): string {
  const digits = Number.isInteger(usd) ? 0 : 2;
  const amount = Math.abs(usd).toLocaleString("en-US", {
    minimumFractionDigits: digits,
    maximumFractionDigits: digits,
  });
  return `${usd < 0 ? "-" : ""}$${amount}`;
}

function verdict({ cheapest, less, servers, perServer }: Bill): string {
  const other = `${NAMES[cheapest]}, the cheapest of the other three`;
  if (less === 0) return `Weft costs what ${other}, does.`;
  if (less > 0) return `Weft costs ${dollars(less)} a month less than ${other}.`;
  const why = servers === 1 ? ` A server costs the same with one app on it as with ${perServer}.` : "";
  return `Weft costs ${dollars(-less)} a month more than ${other}.${why}`;
}

function start(root: HTMLElement): void {
  const field = (name: string) => part<HTMLInputElement>(root, `bill-${name}`);
  const load = part<HTMLSelectElement>(root, "bill-load");
  const fields = ["web", "workers", "team", "postgres", "redis", "traffic", "server"].map(field);

  /** The number in a field, held to what the field takes, or its first value where it holds none. */
  const number = (name: string, most: number, whole = true) => {
    const { value, defaultValue, min } = field(name);
    const typed = Number(value.trim() === "" ? defaultValue : value);
    const held = Number.isFinite(typed) ? Math.min(most, Math.max(Number(min), typed)) : Number(defaultValue);
    return whole ? Math.round(held) : Math.round(held * 100) / 100;
  };

  const show = () => {
    const bill = monthlyBill({
      web: number("web", MOST.apps),
      workers: number("workers", MOST.apps),
      load: Object.hasOwn(LOADS, load.value) ? (load.value as Load) : "steady",
      team: field("team").checked,
      postgres: field("postgres").checked,
      redis: field("redis").checked,
      trafficGb: number("traffic", MOST.trafficGb),
      serverUsd: number("server", MOST.serverUsd, false),
    });
    part(root, "bill-verdict").textContent = verdict(bill);
    const cells = (amounts: Bill["total"]) => COLUMNS.map((column) => made("td", "", dollars(amounts[column])));
    const head = (label: string) => {
      const cell = made("th", "", label);
      cell.scope = "row";
      return cell;
    };
    part(root, "bill-rows").replaceChildren(
      ...bill.rows.map((row) => made("tr", "", head(row.label), ...cells(row))),
      made("tr", "bill-total", head("A month"), ...cells(bill.total)),
    );
    for (const column of COLUMNS) part(root, `bill-how-${column}`).textContent = bill.how[column];
  };

  const held = (input: HTMLInputElement) => (input.type === "checkbox" ? (input.checked ? "yes" : "no") : input.value);
  const typed = () => {
    keep(
      Object.fromEntries(
        [load, ...fields].map((input) => [input.name, input === load ? load.value : held(input as HTMLInputElement)]),
      ),
    );
    show();
  };

  const address = kept();
  const busy = address.get("load") ?? "";
  if (Object.hasOwn(LOADS, busy)) load.value = busy;
  for (const input of fields) {
    const value = address.get(input.name);
    if (value === null) continue;
    if (input.type === "checkbox") input.checked = value === "yes";
    else input.value = value;
  }
  for (const input of [load, ...fields]) input.addEventListener("input", typed);
  copies(part<HTMLButtonElement>(root, "bill-link"), () => location.href);
  show();
}

const root = document.querySelector<HTMLElement>("[data-paas-bill]");
if (root) start(root);
