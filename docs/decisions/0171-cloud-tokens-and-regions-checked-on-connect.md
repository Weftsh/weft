# 0171: A cloud's token is scoped as each provider allows, and its region is checked on connect

Date: 2026-12-10. Status: accepted.

## Question

The PRD's autoscaling: a team connects a cloud account "with an API token (scoped as narrowly as each provider
allows)" and "picks a preferred provider and region", behind a `ComputeProvider` port with "create, destroy, list,
sizes, regions, prices". Weft asked for "an API token for the account, allowed to create and delete servers" and
said no more, so a person made a full-access token, the widest one there is. And it took any region that looked
like a name: `hetzner --region fra1` (a DigitalOcean region) connected, its price read as unknown, and the first
server the autoscaler asked for was refused by Hetzner minutes later, in the activity log. How narrow can each
provider's token be, and how does Weft catch a region the provider does not have before it is kept?

## Decision

- **Each provider's narrowest token, named in its own words** (`CloudKind::token_needs`), from the providers' own
  documentation as it stood on 10 December 2026:
  - **DigitalOcean** has custom-scoped personal access tokens, one scope per endpoint, and an expiration on every
    token. Weft's calls need `droplet:create`, `droplet:read`, `droplet:delete`, `image:read` and `tag:create`
    (a droplet is made from an image and tagged `weft`), `sizes:read` and `regions:read` (its sizes and their
    prices), and for an edge address `reserved_ip:create`, `reserved_ip:read`, `reserved_ip:update` and
    `reserved_ip:delete`.
  - **Hetzner Cloud** tokens are Read or Read & Write and open the whole project they are made in. The narrowest
    is a Read & Write token of a project kept for Weft's servers alone.
  - **Vultr** keys belong to an organization user, each with an optional expiry date, and the user's policy says
    which actions it may take: `compute.instance.Create`, `.Read`, `.List` and `.Delete`, `account.plan.List`, and
    for an edge address `network.reservedip.Create`, `.Read`, `.List`, `.Update` and `.Delete`.

  The CLI's help, the dashboard's form and the guide say it where the token is asked for, and a token the provider
  refuses (a wrong one, one that ran out, or one missing a scope, which DigitalOcean answers with a 403) is told
  back with what it needs.
- **The region is checked against the provider, on connect.** `ComputeProvider::regions(token, size)` lists where
  the provider offers the size Weft makes, read from the same lists Weft prices from (DigitalOcean's sizes,
  Hetzner's pricing, Vultr's plans). Connecting with a region not in that list keeps nothing and says which regions
  there are: "`fra1` is not a region where hetzner makes Weft's servers (cx22): it has fsn1, hel1 and nbg1". A
  provider that cannot be reached for the list refuses the connect as unavailable, as one that cannot list its
  servers does: nothing is kept that was not checked.
- **A new token opens the account Weft's servers stand in** (changed 21 December 2026). A provider answers "no such
  server" for one in another account, or another Hetzner project, and Weft reads that as a server already gone. A
  token pasted from the wrong project was kept, and from then on each server Weft removed, and the edge address, was
  reported gone and billed on where it stood. Connecting again now checks that the token sees what Weft made there
  (its servers and the team's edge address). What it does not see is asked of the token it replaces: what neither sees
  is gone, and what the old one still sees refuses the new one, by name. Where the old one no longer answers, one
  thing seen is enough. A person whose servers are all gone and whose old token ran out, or who means to change
  accounts and remove the servers themselves, says so with `--leave-servers`. The dashboard's form offers the same under
  the refusal, "Connect all the same", which asks once more with the provider's name typed. Changed 28 December 2026
  (#1703): a server asked for less than ten minutes ago whose answer was lost, and which neither token sees, may still be
  made in the old account. It was taken for gone, and then billed there with its place freed. The new token is now refused
  until the provider can be asked, with the minutes that takes, as removing that server is. Which account a token is of
  cannot be told, so a new token of the same account waits as well. `--leave-servers` does not wait. The form offers
  nothing beside that wait (#1744): only the refusal that names `--leave-servers` has the button.
- **The scenarios name real regions.** The features' cloud in memory offers each provider's own region names for
  that provider's size (`FakeCloud::offering`), so a scenario reads `hetzner --region fsn1` as a person would type it.

## Consequences

- A team that connected an account in a region its provider lacks keeps it: the check is at connect, and the
  autoscaler's refusals in the activity log are what such an account shows until it is connected again.
- The guidance is text kept by hand from the providers' docs. A provider that renames a scope makes it wrong
  until it is changed here; DigitalOcean's 403 then names the scope in its own message.

## Tested

- The domain says each provider's token in its own words (`says_what_each_providers_token_may_do_in_its_own_words`).
- `ComputeProvider`'s contract names the account's region among those that offer its size, sorted, each once, and
  refuses a wrong token for the list (`names_the_regions_that_offer_its_size`, `refuses_a_wrong_token`): the fake and
  the three adapters against their stand-ins pass it, and the run against the real vendors (decision 0125) has the
  same case, not yet run with real tokens.
- Each adapter reads the regions from the list it prices from: DigitalOcean's sizes, leaving out a size it no longer
  makes (`available: false`), Hetzner's pricing by location, Vultr's plans; a size none of them offers has none.
- The fake offers a size only where a test says (`offers_a_size_only_where_a_test_says`).
- Connecting refuses a region the provider lacks with those it has, keeps nothing, and takes a region as typed with
  space and capitals (`refuses_a_region_the_provider_lacks_and_names_those_it_has`); a refused token says what token to
  make, the provider's own full stop said once (`a_refused_token_says_what_token_to_make`,
  `ends_the_providers_words_once_before_saying_what_token_to_make`); `clouds.feature` holds both through the CLI.
- `weft clouds connect --help` lists each provider's token (`says_under_connects_help_what_token_each_provider_takes`),
  and the dashboard's form describes its token field with the chosen provider's (`specs/features/dashboard/clouds.feature`,
  from `web/sdk/src/clouds.ts`, which the contract's TypeScript test holds to the domain).
- By hand, on the e2e stack against the cloud stand-in: every provider's wrong region and refused token, through the
  CLI, `weft mcp` and the dashboard at 1280 and 390 px ([docs/e2e.md](../e2e.md), flow 160).
