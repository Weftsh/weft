// The sizes a provider offers for the servers Weft makes in a cloud account, in words: `cx32 · 4 vCPUs · 8 GB ·
// 80 GB disk`.

import type { CloudSize } from "@weft/sdk";

import { money } from "./cloud-words.ts";

/** The size Weft picks for each provider when none is picked: 2 vCPUs and about 4 GB. */
const DEFAULT_SIZE: Record<string, string> = {
  hetzner: "cx22",
  digitalocean: "s-2vcpu-4gb",
  vultr: "vc2-2c-4gb",
};

export function defaultSize(provider: string): string {
  return DEFAULT_SIZE[provider] ?? "";
}

/** Memory in megabytes, in gigabytes: `4 GB`, `0.5 GB`. */
export function gigabytes(memoryMb: number): string {
  const gb = memoryMb / 1024;
  return `${Number.isInteger(gb) ? gb : gb.toFixed(1)} GB`;
}

/** One size as a choice reads: `cx32 · €8.99 a month · 4 vCPUs · 8 GB · 80 GB disk`, and `(default)` on the one
 * Weft picks. The price comes right after the name, so a phone still shows it. */
export function sizeLabel(size: CloudSize): string {
  const parts = [
    size.size,
    `${size.vcpus} ${size.vcpus === 1 ? "vCPU" : "vCPUs"}`,
    gigabytes(size.memory_mb),
    `${size.disk_gb} GB disk`,
  ];
  // The price comes right after the name, so a phone's narrow closed select, which cuts the end, still shows it.
  if (size.price_cents !== undefined && size.currency)
    parts.splice(1, 0, `${money(size.price_cents, size.currency)} a month`);
  return `${parts.join(" · ")}${size.default ? " (default)" : ""}`;
}

/** What an account's size is called on its row: `cx32`, or the default when the API did not say. */
export function accountSize(cloud: { readonly provider: string; readonly size?: string }): string {
  return cloud.size || defaultSize(cloud.provider);
}
