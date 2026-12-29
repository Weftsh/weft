// The clouds a team's servers can be made in, by name. Apart from what `cloud-words.ts` says of them: every row on the
// Servers page names its cloud, and would bring all of that with it (decision 0042).

export const PROVIDERS = [
  { value: "hetzner", label: "Hetzner" },
  { value: "digitalocean", label: "DigitalOcean" },
  { value: "vultr", label: "Vultr" },
] as const;

/** The provider's own name for itself: `Hetzner`, `DigitalOcean`. */
export function providerName(provider: string): string {
  return PROVIDERS.find((p) => p.value === provider)?.label ?? provider;
}
