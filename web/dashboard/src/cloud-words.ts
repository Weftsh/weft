// What the CLI says of a cloud account's changes (`weft clouds`), so the page and the terminal say the same.

import type { Cloud, CloudServerMade } from "@weft/sdk";

export const PROVIDERS = [
  { value: "hetzner", label: "Hetzner" },
  { value: "digitalocean", label: "DigitalOcean" },
  { value: "vultr", label: "Vultr" },
] as const;

export const SCALING = [
  { value: "on", label: "On" },
  { value: "dry-run", label: "Dry run" },
  { value: "off", label: "Off" },
] as const;

/** The provider's own name for itself: `Hetzner`, `DigitalOcean`. */
export function providerName(provider: string): string {
  return PROVIDERS.find((p) => p.value === provider)?.label ?? provider;
}

/** A price in a currency's smallest unit, as the CLI writes it: `$24.00`, `€4.51`, `£5.00`, `6.99 CHF`. */
export function money(cents: number, currency: string): string {
  const amount = `${Math.floor(cents / 100)}.${String(cents % 100).padStart(2, "0")}`;
  const sign = ({ USD: "$", EUR: "€", GBP: "£" } as Record<string, string>)[currency];
  return sign ? `${sign}${amount}` : `${amount} ${currency}`;
}

/** What the account costs a month at most with `servers` allowed, or undefined when its provider did not say. */
export function most(cloud: Cloud, servers = cloud.max_servers): string | undefined {
  if (cloud.price_cents === undefined || !cloud.currency) return undefined;
  return money(cloud.price_cents * servers, cloud.currency);
}

/** As the CLI says it: `up to 5 servers there, about €22.55 a month at most: €4.51 each` (decision 0073). */
function upTo(cloud: Cloud, there: string): string {
  const servers = cloud.max_servers === 1 ? `1 server${there}` : `up to ${cloud.max_servers} servers${there}`;
  const atMost = most(cloud);
  if (atMost === undefined) return `${servers}; ${cloud.provider} did not say what one costs a month`;
  return `${servers}, about ${atMost} a month at most: ${most(cloud, 1)} each`;
}

export function connected(cloud: Cloud): string {
  return `Connected ${cloud.provider} in ${cloud.region}: Weft may run ${upTo(cloud, " there")}. Make one with its Make a server button, or with \`weft servers create ${cloud.provider}\`.`;
}

export function limited(cloud: Cloud): string {
  return `${cloud.provider} may now run ${upTo(cloud, "")}.`;
}

/** Near or at its limit, what happens next; nothing with room to spare. */
export function headroom(cloud: Cloud): string | undefined {
  if (cloud.headroom === "near") return "Near its limit: one more server and Weft adds no more.";
  if (cloud.headroom === "at-limit") return "At its limit: Weft adds no servers, and apps keep serving on what exists.";
  return undefined;
}

export function scaled(cloud: Cloud): string {
  if (cloud.scaling === "on") {
    return `Autoscaling is on in ${cloud.provider}: Weft adds and removes servers there as load changes.`;
  }
  if (cloud.scaling === "dry-run") {
    return `Autoscaling in ${cloud.provider} is a dry run: the Team page's Activity says what it would do, and nothing is done.`;
  }
  return `Autoscaling is off in ${cloud.provider}: servers are made and removed only by hand.`;
}

export function made(server: CloudServerMade): string {
  const at = server.ipv4 ? ` at ${server.ipv4}` : "";
  return `Made ${server.id} in ${server.provider} ${server.region}${at} (${server.machine}). It installs Weft as it first boots and shows as online here once its agent calls, in a few minutes.`;
}
