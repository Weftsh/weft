// Generated from weft_domain::CloudKind: do not edit. After changing what a token needs, run
// `WEFT_WRITE=1 cargo nextest run -p weft-contracts typescript` (a test fails until you do).

/** The token to give Weft for each provider's account: the narrowest that provider allows. */
export const TOKEN_NEEDS = {
  digitalocean: "A personal access token with custom scopes: droplet:create, droplet:read, droplet:delete, image:read, tag:create, sizes:read and regions:read, and for an edge address reserved_ip:create, reserved_ip:read, reserved_ip:update and reserved_ip:delete. Give it an expiration, and connect again with a new token before it runs out.",
  hetzner: "A Read & Write token of a project kept for Weft's servers alone: a Hetzner token opens its whole project, so one of its own keeps Weft out of everything else.",
  vultr: "An API key of an organization user kept for Weft, whose policy allows compute.instance.Create, compute.instance.Read, compute.instance.List, compute.instance.Delete and account.plan.List, and for an edge address network.reservedip.Create, Read, List, Update and Delete. Give it an expiration date, and connect again with a new key before it runs out.",
} as const;
