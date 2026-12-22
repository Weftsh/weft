# 0191: The size of the servers Weft makes in a cloud account

Date: 2026-12-19. Status: accepted.

## Question

Decision 0021 had Weft pick one size for every server it makes in a cloud account: 2 vCPUs and about 4 GB
(`s-2vcpu-4gb` on DigitalOcean, `cx22` on Hetzner, `vc2-2c-4gb` on Vultr), and said customers never pick sizes. A team
whose apps need more, or less, could not say so. How can a team pick the size without making connecting an account
harder?

## Decision

- The size is the account's, kept with it (`team_cloud_accounts.size`, empty for the size Weft picks, which every
  account connected before has). Every server made there afterwards, by a person or by the autoscaler, is of it.
  Servers already made keep theirs.
- Left alone, nothing changes: connecting without a size takes the size Weft picks, or keeps the size the account
  already has when it is connected again. In the dashboard the choice waits under "Advanced", which says what it
  comes to (`Weft runs at most 3 servers there, each of cx22`).
- The choices are the provider's own, live: DigitalOcean's `GET /v2/sizes`, Hetzner's `GET /v1/server_types` with
  `GET /v1/pricing`, and Vultr's `GET /v2/plans`, kept to sizes the region offers just now and that run the x86 Ubuntu
  image Weft installs (no Arm, no deprecated types, no bare metal), each with its vCPUs, memory, disk and monthly
  price, smallest first.
- `clouds.connect` takes an optional `size`; `clouds.size` changes a connected account's; `clouds.sizes` lists a
  connected account's choices; `clouds.sizes_for_token` lists them before connecting, with a token used for that call
  alone and never kept. A size is checked with the provider: one it does not offer in the region is refused, naming
  those it does, and nothing is kept or changed.
- A change reads what a server costs again, for the servers made after it. Those already made keep their price as they
  keep their size, so the account's cost a month at most counts each at its own (decision 0073, changed 22 December 2026).

## Consequences

Quick setup stays as it was; a team that wants another size finds it under Advanced, or with `--size`, and can change
it later from the account's row. The port `ComputeProvider` gains `sizes`.
