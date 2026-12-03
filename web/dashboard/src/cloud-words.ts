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

export function connected(cloud: Cloud): string {
  return `Connected ${cloud.provider} in ${cloud.region}: Weft may run up to ${cloud.max_servers} servers there. Make one with its Make a server button, or with \`weft servers create ${cloud.provider}\`.`;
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
