# 0021: Servers Weft creates in your own cloud account

Date: 2026-12-02. Status: accepted; the automatic, load-based loop is the next step.

## Question

The PRD's v1 has "servers we create and remove automatically in the customer's own cloud accounts
(DigitalOcean, Hetzner or Vultr at launch; load-based autoscaling)", behind "a ComputeProvider port (create,
destroy, list, sizes, regions, prices)", with "one admin setting: max servers" and "cloud-init installs the
agent, so no SSH is needed". The site says "connect DigitalOcean, Hetzner or Vultr and we create one". What
comes first, and how?

## Decision

- **The `ComputeProvider` port** creates, lists (by a tag, so Weft only ever sees its own servers) and destroys
  servers with a token the customer gave. Its contract runs over an in-memory cloud and over each provider's
  adapter against a stand-in for that provider's API, written from its documentation.
- **One adapter crate for the three providers** (`weft-adapter-cloud`): they are plain REST APIs that differ
  in paths and payloads, none has an SDK to keep behind the port, and one HTTP client serves all three. Each
  provider is a module; a fourth is another module and another stand-in.
- **`weft clouds connect <provider> --region <region> --max-servers <n>`** connects an account. The token is
  read from the provider's own CLI variable (`DIGITALOCEAN_TOKEN`, `HCLOUD_TOKEN`, `VULTR_API_KEY`) or piped
  in, never a flag; the control plane checks it by listing the account's servers, then keeps it sealed. One
  account per provider; connecting again replaces it, with a token that sees the servers Weft made there (decision
  0171, changed 21 December 2026). `weft clouds list` and `weft clouds disconnect`
  (refused while Weft still runs servers there) complete it. Changed 22 December 2026: the store weighs the servers and
  forgets the account in one step, under the lock a reservation takes. Read apart, a server the autoscaler reserved in
  between was made, and billed, in an account whose token Weft had just forgotten (`specs/tla/CloudLimit.tla`).
- **`weft servers create <provider>`** creates a server in that account, within its limit: Ubuntu 24.04, a
  size Weft picks (2 vCPUs and about 4 GB: `s-2vcpu-4gb`, `cx22`, `vc2-2c-4gb`), tagged `weft`, with the
  install script as its cloud-init. It installs Weft as it first boots and is listed as `provisioning` until
  its agent calls. `weft servers destroy <id>` removes it from the account.
- **What cloud-init carries**: the install script holds the agent's token (decision 0016), and a cloud's user
  data can be read by anyone who can read the account. The account is the customer's own, as the server is.

## What this leaves for later

- **The automatic loop**: agents reporting memory and load, the scheduler placing apps by free memory, and
  `weft_domain::autoscale::decide` (modelled in `specs/tla/Autoscaler.tla`) creating and draining servers on
  its own, with a dry-run mode and every action in the activity log.
- Sizes, regions and prices read from each provider, and the estimated monthly cost shown with the limit.
- A token per server for its agent, rather than the one every server shares.
