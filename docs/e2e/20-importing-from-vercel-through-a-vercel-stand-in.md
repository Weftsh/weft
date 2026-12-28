# 20. Importing from Vercel, through a Vercel stand-in

`tools/e2e/up.sh` starts `tools/e2e/vercel.mjs` on :4703, which answers the three calls an import makes to
Vercel's API (the project, its variables decrypted, its domains) and points the control plane at it with
`WEFT_VERCEL_API_URL`. Every token but one starting `bad-` sees three projects: `storefront`, linked to `acme/shop`,
`long-names`, whose one variable has a name wider than a phone, and `loose`, linked to nothing.

```sh
source tools/e2e/env.sh
umask 077; [ -f $E/vercel-token ] || openssl rand -hex 16 > $E/vercel-token
VERCEL_TOKEN=bad-token $W import vercel storefront                 # 4: Vercel did not accept the token
VERCEL_TOKEN=$(cat $E/vercel-token) $W import vercel nothing-here  # 5: no project called nothing-here
VERCEL_TOKEN=$(cat $E/vercel-token) $W import vercel loose         # 3: not linked to a GitHub repository
VERCEL_TOKEN=$(cat $E/vercel-token) $W import vercel storefront
$W env list storefront && $W domains list storefront && $W deploy storefront
r storefront.weft.localhost /cart && r www.storefront.example /cart
```

The import made `storefront` from `acme/shop` with `GREETING` for production and previews and the domain
`www.storefront.example`; said "Carried the build settings made on Vercel's dashboard: build command `npm run build
--if-present`." (decision 0098), which `weft projects get storefront` then showed as its build command; and named the
four things it left behind, each with what to do instead: `API_SECRET` (sensitive: `weft env set storefront
API_SECRET`), `DEBUG` (development only), `storefront.vercel.app` and the branch domain `staging.storefront.example`.
A second import said "into the project it already had". Deployed, its build log showed `$ npm run build --if-present`
after `$ npm install`, both addresses answered `shop v1 greeting=from-vercel path=/cart`, and the activity log listed
both imports and the deploy. Last run 6 December 2026 (the stack started with `WEFT_E2E_MEMORY_MB=4096`, its server
full of earlier flows' productions at the default 2048).

The switch from Vercel (decision 0098), on the same stack restarted on this tree's binaries, whose control plane checks
custom domains against the DNS stand-in (records made at :4708, as in flow 85):

```sh
dns() { curl -s --noproxy '*' -XPOST http://127.0.0.1:4708/_stand-in/records -d "$1"; }
$W domains remove storefront www.storefront.example         # so a new project can take it
dns '{"name":"www.storefront.example","cname":"cname.vercel-dns.com"}'
VERCEL_TOKEN=$(cat $E/vercel-token) $W import vercel storefront --name shop6
H=$(host shop6.weft.localhost)      # its free address, taken before the domain is verified
$W deploy shop6 && ready shop6                               # step 1
dns '{"name":"www.storefront.example","cname":"'$H'"}' && $W domains list shop6   # step 2, 20 s later
r www.storefront.example /
```

The import ended with "The switch from Vercel:", "1. Deploy production first, so it answers once DNS points here:
weft deploy shop6", "2. www.storefront.example points at Vercel (cname.vercel-dns.com): make it CNAME www
shop6.weft.localhost at the DNS provider for storefront.example.", then "Weft takes each domain's certificate as soon
as its record resolves. `weft domains list shop6` says when each is live.", and no "Deploy it with" line. Following
both steps, `weft domains list shop6` read `http`, "Live over HTTP: it points at production, and no public authority
issues certificates for its name." (a `.example` name), and the router answered `shop v1 greeting=from-vercel path=/`
for `www.storefront.example`. The same import with `--json` (into `shop7`, the domain taken back again) carried
`switch`: the domain with its record (`CNAME www shop7.weft.localhost` in zone `storefront.example`), `status`
`elsewhere` and `status_detail` `Vercel (cname.vercel-dns.com)`, and `production` null. On the dashboard's Projects page,
signed in as octocat, importing into `shop8` listed "The switch from Vercel" as the same two numbered steps, the
record and the command as code, with the certificate line under them and "Open shop8." after; at 390 px (into `shop9`)
nothing scrolled sideways. `www.storefront.example` went back to `storefront` afterwards. Last run 6 December 2026.

## Last run

- Date: 2026-12-06
- Flow: Importing from Vercel, through a Vercel stand-in: a refused token, a project that is not there, one linked to no repository, then a project made with its repository, variables, custom domain and the build command set on Vercel's dashboard, each thing left behind named; deployed, the build runs that command and the app reads the imported variable on its URL and on the domain; the import walks each domain's switch from where DNS points it now (Vercel), and following its steps the domain goes live on Weft
- Result: Pass
