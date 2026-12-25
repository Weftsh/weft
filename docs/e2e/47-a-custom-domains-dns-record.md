# 47. A custom domain's DNS record

The stack (`tools/e2e/up.sh`: its control plane publishes Weft's names, answering DNS on :5353), `shop` in production
on srv_a, which says it is at 127.0.0.1 (`WEFT_DNS_PRIVATE_ADDRESSES=1`), and `quiet`, whose build fails, so it runs
nowhere.

```sh
$W domains add shop app.shop.example
$W domains list shop
$W --json domains list shop
$W domains add quiet shop-quiet.example
r www.shop.example /cart; r shop.example /cart
```

Adding `app.shop.example` said "Added app.shop.example to shop. Make this record at the DNS provider for shop.example:",
then `CNAME  app  shop.weft.localhost`, then "Production answers on https://app.shop.example once it resolves." The list
gave a row per record: `app.shop.example CNAME app shop.weft.localhost`, `shop.example A @ 127.0.0.1` (an apex cannot
be a CNAME, so it gets the address of the server production is placed on) and `www.shop.example CNAME www
shop.weft.localhost`; as JSON each domain carries `records`, each with `type`, `name`, `zone` and `value`. `weft mcp`'s
`list_domains` answered the same. For `quiet`, `shop-quiet.example` said "quiet runs on no server yet, so there is no
address to point shop-quiet.example at: `weft domains list quiet` shows the record to make once it does.", and its row in
the list read `- - once quiet runs on a server`, while `www.quiet.example` still got its CNAME to `quiet.weft.localhost`,
which points wherever quiet will run. Weft's name server on :5353, asked directly, answered `shop.weft.localhost` with
127.0.0.1 (TTL 60) and refused `www.shop.example` (REFUSED: it is the customer's zone, not Weft's). The router answered
both custom names with "shop v1 greeting=hello path=/cart".

Then the Domains tab at 1280 px and at 390 px, signed in as monalisa: adding a domain said "Added app.shop.example. Make
the record below at the DNS provider for shop.example: production answers on app.shop.example once it resolves.", each
row showing its record under Type, Name and Value, and quiet's row said "Once quiet runs on a server, this says which DNS
record to make." Neither width scrolled sideways or logged an error. Looking at the first screenshots found two faults:
the sentence naming the zone repeated above every row, and each row's columns sat where its own text pushed them, so no
two rows lined up. The table now has fixed columns and the sentence is its caption for screen readers alone; at 390 px
its Type and Name columns narrow, so a value like `shop.weft.localhost` stays on one line. Last run 4 December 2026.

## Last run

- Date: 2026-12-04
- Flow: A custom domain's DNS record: added through the CLI, MCP and the dashboard, each told the one record to make (a `CNAME` to production's name under a zone's apex, an `A` record for the apex itself), and nothing for a project running nowhere yet; the router answering both; Weft's name server answering production's name and refusing the custom domain
- Result: Pass (decision 0064), after a fix found by looking: the dashboard's records did not line up from one domain to the next
