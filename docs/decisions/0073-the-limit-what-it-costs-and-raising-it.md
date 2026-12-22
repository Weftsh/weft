# 0073: The server limit, what it costs, and raising it

Date: 2026-12-05. Status: accepted.

## Question

The PRD, on autoscaling: "One admin setting: max servers. Set when the token is connected, shown with an estimated
monthly cost. Near the limit we alert; at the limit we stop adding servers, keep every app serving on what exists, and
offer a one-click raise." Its risk table lists the same against a runaway bill, and its ComputeProvider port has
"create, destroy, list, sizes, regions, prices". Until now the limit was set only by connecting the account again
with its token (decision 0021), nothing said what it could cost, and the autoscaler said only that it held at the
limit (decision 0025), once. Where does the price come from, what counts as near, and what is the raise?

## Decision

- **The price is the provider's own**, read through the port: `ComputeProvider::monthly_price(token, region,
  size)`, for the one size Weft makes in the account (decision 0021) in its region, in the provider's currency:
  DigitalOcean's `price_monthly` for the size (US dollars), Hetzner's monthly gross price for the server type in that
  location (euros), Vultr's plan's `monthly_cost` (US dollars). It is read when the account is connected and whenever
  its limit changes, and kept with the account; it is not read again on its own. When the provider does not answer
  with one, the account is connected, or its limit changed, all the same, and the cost reads as unknown until the next
  change.
- **The estimate is what the account costs at most** if Weft runs every server it may, before the provider's taxes and
  extras (traffic, backups) where its price leaves them out. Changed 22 December 2026: it is the servers Weft runs there,
  each at the price kept with it as it was made, and one at the price of now for each more the limit allows; it was the
  limit times the price of now, so a team that picked a smaller size (decision 0191) read less than it was already paying
  for the larger servers it kept. A server of the account's own size is counted at no less than the price of now, as a
  provider that raises a price may raise it for the servers that run. Where a server's price is not known and the account
  no longer makes its size, the most is said to be unknown, not guessed. The control plane alone works it out, for the
  limit and for the raise (`raised_a_month`), and the CLI and the dashboard say its number. A price read while a person
  picks another size, or another region, is kept only for the size and the region it was asked for. `weft clouds connect`
  and `weft clouds list` say it ("up to 5 servers, about €22.55 a month at most: €4.51 each"), as does the account's
  row on the Servers page; the API gives the price in cents and its currency, and the estimate, in `clouds.list`.
- **Near the limit is one server short of it**, with at least one running: 4 of 5, 1 of 2. At the limit is every
  server it allows. The account's row says which, in words that say what happens next ("Near its limit: one more
  server and Weft adds no more"; "At its limit: Weft adds no servers, and apps keep serving on what exists"). The
  autoscaler writes it to the activity log once when a server it adds brings the account near its limit, and once
  when it holds at the limit (decision 0025's entry), each with the command that raises it. The activity log is the
  alert in v1, as for uptime (decision 0055).
- **The raise is one operation**: `clouds.limit` (`weft clouds limit <provider> <servers>`, MCP `set_cloud_limit`,
  `PUT /v1/clouds/{provider}/limit`, as `clouds.scaling` is), which sets the limit without the token, reads the price again and says the new
  estimate. On the Servers page, an account near or at its limit offers it in one click: "Raise to N", N being two
  more than the limit, the new estimate beside it. The change is in the activity log.
- **A limit is never set below the servers Weft runs in the account**, whether by `clouds.limit` or by connecting the
  account again: it is refused (exit code 6, "hetzner runs 4 of Weft's servers: set at least 4, or remove servers
  first"). The check and the change are one step in the store, under the lock reservations take (decision 0038),
  and a reservation now counts against the limit the store holds as it reserves, not one its caller read with the
  account before, so a server being reserved at the same moment cannot slip past a limit lowered beneath it.
  `specs/tla/CloudLimit.tla` holds it: reservations, removals and changes of the limit in any order, and never more
  servers kept than the limit; a reservation against a limit read earlier, and a limit set without the check, must
  each break.

## Why

- The provider's own price, read where it is used, is the only estimate that stays true as providers change prices
  and as Weft changes the size it makes; a price list in Weft's code would drift.
- Reading it at connect and at a change keeps the dashboard's five-second reads off the provider's API, and a price
  that moves between changes moves the estimate only slightly.
- Two more servers is a step a person can take without thinking about it, and small enough that a runaway is still
  caught at the next limit.

## Consequences

- An estimate in a provider's currency is shown as that currency; accounts in different currencies are not summed.
- An account connected before this decision shows no cost until its limit is set again, or it is connected again.
- Lowering a limit that is in use takes removing servers first: Weft does not destroy servers to meet a new limit.
