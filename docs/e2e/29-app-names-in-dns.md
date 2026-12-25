# 29. App names in DNS

`up.sh` starts the control plane with `WEFT_DNS_LISTEN=127.0.0.1:5353 WEFT_DNS_PRIVATE_ADDRESSES=1` (everything
here is at 127.0.0.1, a private address). Its log says `app names are answered here over UDP and TCP
domains=weft.localhost, preview.weft.localhost address=127.0.0.1:5353 name_servers=127.0.0.1 private_addresses=true`,
then a line for each name its first pass published: `a name is published domain=shop.weft.localhost addresses=127.0.0.1`
and every preview.
`node tools/e2e/resolve.mjs NAME` asks it as a resolver does (Node's own, c-ares): `shop.weft.localhost`, in any
letter case, and `main--shop.preview.weft.localhost` answer `127.0.0.1`; `spa.weft.localhost` (spa has nothing in
production), `nothing.weft.localhost` and `a.shop.weft.localhost` answer `ENOTFOUND`; `example.com` `EREFUSED`;
`weft.localhost NS` names the name server, `preview.weft.localhost SOA` gives its SOA (hostmaster at the domain,
60 s for a name that is not there), and `weft.localhost` itself `ENODATA`. A branch pushed to acme/shop and
deployed (`$W deploy shop --branch dns-check`) resolved 42 ms after `$W deployments list shop` showed it ready: the
loop is woken by the build's report, not its 30-second timer. The control plane will not start with
`WEFT_DNS_NAMESERVERS=ns1.weft.localhost` (a name inside its own domain), `WEFT_DNS_LISTEN=5399` (no address) or
a port already taken, and says which. Last run 3 December 2026.

Through Cloudflare: `WEFT_E2E_DNS=cloudflare tools/e2e/up.sh` starts a stand-in for Cloudflare's API
(`tools/e2e/cloudflare.mjs`, with the zone `weft.localhost` and an owner's `www` record in it) and gives the
control plane `WEFT_CLOUDFLARE_TOKEN` in place of `WEFT_DNS_LISTEN`; its log says "app names are
published in their domains' zones" with `provider="Cloudflare"`. `curl :4704/__records` then lists every
app's production and preview name as an A record at 127.0.0.1, TTL 60, not proxied, with Weft's comment, and the
owner's `www` record as it was. A branch deployed (`$W deploy shop --branch cf-check`) had its record 972 ms after
it was ready (passes that call an API are two seconds apart at least); a record with Weft's comment planted at
`gone.weft.localhost` was removed by the next 30-second pass (`a name is removed domain=gone.weft.localhost`). A control
plane with a token the stand-in refuses logs "Cloudflare refused the token: Authentication error (10000). It needs
Zone → DNS → Edit on the zones that hold Weft's domains"; one whose platform domain no zone holds says "Cloudflare
has no zone holding apps.example.net that this token can see"; neither log holds the token. It will not start
with both `WEFT_DNS_LISTEN` and `WEFT_CLOUDFLARE_TOKEN`, or with `WEFT_CLOUDFLARE_API_URL=api.cloudflare.com`.
Last run 3 December 2026.

Through Route 53: `WEFT_E2E_DNS=route53 tools/e2e/up.sh` starts moto's Route 53 (`tools/e2e/route53.sh`, with a
public hosted zone for `weft.localhost` and an owner's `www` A record in it) and gives the control plane a key in
`WEFT_ROUTE53_ACCESS_KEY_ID` and `WEFT_ROUTE53_SECRET_ACCESS_KEY`; its log says "app names are published
in their domains' zones" with `provider="Route 53"`. `tools/e2e/route53.sh records` then lists
every app's name as an A record at 127.0.0.1, TTL 60, each with a TXT record holding Weft's mark beside it, and the
owner's `www` as it was. A branch deployed (`$W deploy shop --branch r53-check`) had its record 2.0 s after it was
ready (passes are five seconds apart at least); an A record and Weft's mark planted at `gone.weft.localhost` were
removed 12 s later. With an A record of the owner's at `owned--shop.preview.weft.localhost`, a branch deployed as
`owned` was ready and its name left to the owner: the log said once "a name is not published
domain=owned--shop.preview.weft.localhost error=the DNS provider refused: owned--shop.preview.weft.localhost has
records of its owner's in Route 53
(A): Weft leaves them as they are", and the other names were kept as before. With Route 53 unreachable the log
says "names in DNS were not brought up to date error=DNS is unavailable right now: Route 53: io: Connection refused",
and neither it nor any other line
holds the secret key or session token. It will not start with Route 53's key and `WEFT_CLOUDFLARE_TOKEN` ("are both
set ... so keep one"), with a key id and no secret ("go together"), or with `WEFT_ROUTE53_API_URL` holding a path.
moto takes any key, so a refused one is held by `weft-adapter-route53`'s tests, not here. Last run 3 December 2026.

## Last run

- Date: 2026-12-03
- Flow: App names in DNS: the control plane answers for its domains on :5353; every app's production and preview names resolve to srv_a, a new branch's 42 ms after its deploy is ready; a name nothing runs at is NXDOMAIN, example.com REFUSED; NS and SOA at each domain; bad settings stop it at start. Through a Cloudflare stand-in: every name a DNS-only record with Weft's comment, the owner's record untouched, a stale one removed, a refused token explained. Through Route 53 (moto): each name marked by a TXT record, a stale one removed, a name the owner holds left to them without holding back the rest
- Result: Pass (decision 0050)
