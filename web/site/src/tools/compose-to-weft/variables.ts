// What becomes of a service's variables: set by a command as they stand, asked for on standard input, or left out
// because Weft would refuse them. A value reaches a command line, where the shell's history keeps it and every process on
// the machine can read it, only where it is known to be harmless.

import { harmless, looksSecret, refusedVariable } from "../common/commands.ts";

export type Settled =
  | { how: "set"; value: string; calls?: string }
  | { how: "ask"; why: string; calls?: string }
  | { how: "skip"; why: string };

/** What a service in the file became: the project other projects call, or data that stays where it is. */
export type Became = { project: string } | { data: true };

export interface Named {
  service: string;
  scheme: string;
  port?: number | undefined;
  /** Where its host and port stand in the value. */
  from: number;
  to: number;
}

/** The services whose names stand as a host in `value`: `postgres://app@db:5432/app`, or `db:5432` alone. */
export function hosts(key: string, value: string, services: { has(name: string): boolean }): Named[] {
  const out: Named[] = [];
  for (let at = value.indexOf("://"); at >= 0; at = value.indexOf("://", at + 3)) {
    const scheme = /[a-z][a-z0-9+.-]*$/i.exec(value.slice(Math.max(0, at - 20), at))?.[0].toLowerCase() ?? "";
    const length = value.slice(at + 3).search(/[/?#,\s'"]/);
    const to = length < 0 ? value.length : at + 3 + length;
    const from = value.lastIndexOf("@", to - 1) >= at + 3 ? value.lastIndexOf("@", to - 1) + 1 : at + 3;
    const [service = "", port] = value.slice(from, to).split(":");
    if (services.has(service)) out.push({ service, scheme, port: Number(port) || undefined, from, to });
    if (out.length > 20) break;
  }
  const [host = "", port] = value.split(":");
  const alone = /^\d+$/.test(port ?? "") || (port === undefined && /HOST|ADDR|SERVER|ENDPOINT/i.test(key));
  if (out.length === 0 && alone && services.has(host)) {
    out.push({ service: host, scheme: "", port: Number(port) || undefined, from: 0, to: value.length });
  }
  return out;
}

/** Compose fills `$NAME` and `${NAME}` in from the machine it runs on; `$$` is a dollar sign. */
export const filledIn = (text: string) => /\$[A-Za-z_{]/.test(text.replaceAll("$$", ""));

/** What to do with one variable of a service, whose value is none where the file leaves it to the machine. */
export function settle(key: string, given: string | null, services: ReadonlyMap<string, Became>): Settled {
  const refused = refusedVariable(key);
  if (refused) return { how: "skip", why: refused };
  if (given === null) return { how: "ask", why: "the file leaves it to your machine" };
  if (filledIn(given)) return { how: "ask", why: "Compose fills it in from your machine" };
  if (given === "") return { how: "skip", why: "it is empty, and Weft keeps no empty value" };
  const value = given.replaceAll("$$", "$");
  const named = hosts(key, value, services);
  const data = named.find((host) => "data" in services.get(host.service)!);
  if (data)
    return { how: "ask", why: `it names ${data.service}, which stays behind: give an address your servers can reach` };
  const [first] = named;
  if (first) {
    const { project } = services.get(first.service) as { project: string };
    if (!harmless(key, value) || named.some((host) => host.scheme !== "http")) {
      return { how: "ask", why: `on Weft, ${first.service} is \`http://${project}.internal\``, calls: first.service };
    }
    let moved = value;
    for (const host of named.toReversed()) {
      const { project } = services.get(host.service) as { project: string };
      moved = `${moved.slice(0, host.from)}${project}.internal${moved.slice(host.to)}`;
    }
    return { how: "set", value: moved, calls: first.service };
  }
  if (harmless(key, value)) return { how: "set", value };
  return { how: "ask", why: looksSecret(key, value) ? "it is a secret" : "it may be a secret" };
}
