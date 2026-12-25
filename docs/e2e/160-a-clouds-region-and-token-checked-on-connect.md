# 160. A cloud's region and token checked on connect

Connecting a cloud account asks the provider where it makes Weft's size and whether it takes the token, before
anything is kept (decision 0171). On `up.sh`'s stack, whose control plane reaches the cloud stand-in for all three
providers:

```sh
GOOD=$(openssl rand -hex 16)   # the stand-in takes any token but one starting `bad-`
HCLOUD_TOKEN=$GOOD weft clouds connect hetzner --region fra1 --max-servers 2         # 3: the regions it has
DIGITALOCEAN_TOKEN=$GOOD weft clouds connect digitalocean --region fsn1 --max-servers 2
VULTR_API_KEY=bad-token weft clouds connect vultr --region ewr --max-servers 2      # 3: the key to make
HCLOUD_TOKEN=$GOOD weft clouds connect hetzner --region " NBG1 " --max-servers 2      # connected in nbg1
weft clouds connect --help | tail -4; weft clouds list
```

Read each refusal: a region the provider lacks names those it has; a refused token gives the provider's words, then
the token to make for that provider; nothing is listed after either. Then, signed in to the dashboard, open "Add a
server", "Servers Weft makes in your cloud", and pick each provider: the API token field's description and the
Region's placeholder follow it. Connect Hetzner in fra1 there and read the refusal in the form.

Last run 10 December 2026: see below.

## Last run

- Date: 2026-12-10
- Flow: A cloud's region and token checked with the provider on connect (decision 0171): on `up.sh`'s stack on this build, against the cloud stand-in (`tools/e2e/cloud.mjs`), with a token it takes: `weft clouds connect hetzner --region fra1` exited 3 with "`fra1` is not a region where hetzner makes Weft's servers (cx22): it has ash, fsn1, hel1, hil, nbg1 and sin", digitalocean in fsn1 with its ten regions and vultr in fra1 with its thirteen; with a token starting `bad`, each provider's refusal in its own words and then the token to make (DigitalOcean's custom scopes, a Hetzner project of Weft's own, a Vultr user's policy), exit 3. Vultr's answered "Invalid API token.. An API key": after a fix the provider's full stop is said once. Nothing was kept; then hetzner in " NBG1 " (kept as nbg1), digitalocean in fra1 and vultr in ewr connected. `weft mcp`'s `connect_cloud` in fra1 answered the same refusal (`isError`). `weft clouds connect --help` lists each provider's token. In Chrome as octocat at 1280 and 390 px: the form's API token field is described by the chosen provider's token, changing with Hetzner, DigitalOcean and Vultr, and Region suggests fsn1, fra1 and ewr; Hetzner in fra1 was refused in the form with the regions it has, the token left in its field, no page error and nothing scrolling sideways
- Result: Pass, after a fix
