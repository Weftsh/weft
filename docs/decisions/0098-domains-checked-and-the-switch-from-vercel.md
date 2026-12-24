# 0098: Custom domains checked from outside, the switch from Vercel walked, and Vercel's build settings carried over

Date: 2026-12-06. Status: accepted.

## Question

The PRD: "Custom domain. Add domain → we show one DNS record pointing at the server → cert issued on the server →
live." and "A Vercel importer ... copies projects, env vars and domains, and walks the DNS switch." Weft shows the
record to make (decision 0064) but never whether it was made: decision 0064 says "A domain whose DNS is not yet right is
not reported as such". The importer copies domains and leaves the switch to the owner (decision 0015), and names the
build settings made on Vercel's dashboard instead of carrying them, so those projects need a `vercel.json` edit before
they build. How does Weft tell whether a domain points where it should and is live, how does the importer walk the
switch, and where do Vercel's dashboard settings go?

## Decision

### Each custom domain says where it stands

- **Checked from the control plane, as a visitor's browser reaches it.** DNS is asked as a stub resolver asks it
  (`DomainResolver`, over hickory-proto in `weft-adapter-nameserver`, which Weft's own name server already uses): of
  the system's resolver (the first `nameserver` in `/etc/resolv.conf`), or the one at `WEFT_DOMAIN_RESOLVER`
  (`<address>:<port>`) for an operator whose own resolver sees a different world. The answer keeps the names a
  domain is an alias of (its CNAMEs) as well as its addresses. Then, where it points at production, a TLS handshake
  is made with that address, on port 443 (`WEFT_DOMAIN_HTTPS_PORT` where routers serve HTTPS elsewhere), with the
  domain as its name (`CertificateProbe`, over rustls in `weft-adapter-fetch`), and the certificate checked as a
  browser checks it: for that name, unexpired, and signed by an authority the system trusts (its store, or the
  bundle at `SSL_CERT_FILE`). Nothing is sent once the handshake is done.
- **Where it points at production**: one of the names it is an alias of is production's own name (the CNAME of
  decision 0064, which Weft keeps pointed at production's server), or one of its addresses is one production is reached
  at (its servers' addresses, or the team's edge address, as the zone has them, decision 0050).
- **What it says** (`weft_domain::DomainStatus`), one of:
  - `waiting`: DNS has no record for it: make the one shown.
  - `elsewhere`: it points somewhere else, which is named (Vercel, by its CNAME names `cname.vercel-dns.com` and
    `*.vercel-dns-<n>.com` and its apex addresses `76.76.21.21` and `216.198.79.1`; otherwise the name its CNAME
    names, or its addresses): change it to the record shown.
  - `certificate`: it points at production, and HTTPS does not answer there yet with a certificate valid for it; the
    router asks for one within a minute of its record resolving (decision 0018). Why HTTPS did not answer is kept.
  - `live`: it points at production, and HTTPS answered with a certificate valid for it.
  - `http`: it points at production, under a name no public authority issues certificates for (`.example`, `.test`,
    `.localhost` and the others of decision 0018), so the router serves it over HTTP.
  - `unchecked`: DNS gave no answer either way (it timed out or failed): why is kept.
- **Only production's own addresses are connected to.** HTTPS is never asked of an address a domain's owner chose,
  only of one production is reached at, and only of a public one unless the operator publishes private addresses
  (`WEFT_DNS_PRIVATE_ADDRESSES`, decision 0050): a domain pointed at a private address of production's server says
  `certificate` with the reason. No project's domain can turn a check on the control plane's own network.
- **Checked when it is read.** `domains.add` and `domains.list` (API, CLI, MCP, the dashboard's Domains tab) check each
  of the project's domains at once, each within five seconds, and a control plane keeps each check for twenty seconds
  so a page drawn twice asks once. Nothing acts on it: it is what people read, as the app states of decision 0097 are,
  so it is not stored. (What only shows a project does not wait for a check: changed 24 December 2026, below.)

### The switch from Vercel, walked

- **`weft import vercel` ends with the switch, step by step.** After the project, its variables and its domains are
  copied, the import says, in order: deploy production first if it runs nowhere yet (`weft deploy <name>`), since a
  domain that points at Weft before production runs answers nothing (or deploy again where production runs and the
  import set variables, since a deploy reads them as it starts); then, for each domain, where it points now
  (usually "at Vercel"), the record to make in its place, and that Weft takes its certificate as soon as the record
  resolves; then that `weft domains list <name>` says when each is live. The import's answer carries each domain with
  its record and status, so an agent can follow the same steps.
- **Nothing is changed at the domain's DNS provider for its owner.** The domain's DNS is its owner's, and Weft holds no
  credentials for it.

### Build settings from Vercel's dashboard are the project's own

- **A project has build settings** (`ProjectBuild`): its install command, build command, output directory and
  development command, each set or not. They are used where the repository's own configuration leaves the same setting
  unset, and the framework's preset fills what both leave unset (decision 0011): `vercel.json` (or `platform.json`)
  wins over the project's settings, as on Vercel, where a `vercel.json` key overrides the dashboard's.
  Changed 21 December 2026: the output directory a deploy follows, from here, a configuration or a preset, is read once,
  as a folder of the project's (`OutputDirectory`). A configuration may write it as Vercel lets it (`./dist`, `dist/`,
  `/dist`); one that leaves the project (`../dist`), is in `.git`, or has a backslash or a control character stops the
  deploy and says so. A deploy kept with such a spelling is read the same way: `./dist` serves `dist`, and `../dist`
  serves nothing.
- **The importer carries Vercel's dashboard settings into them** (`buildCommand`, `installCommand`, `outputDirectory`,
  `devCommand`) and says so, instead of naming them as a `vercel.json` edit. Vercel's `framework` setting stays a
  warning: Weft detects the framework from the repository (decision 0011), so nothing is lost when detection agrees.
- **They are set and shown like the project's other settings**: `weft projects update <name> --install-command
  --build-command --output-directory --dev-command` (an empty value clears one), `weft projects get`, the API's
  `projects.update` and `ProjectView.build`, MCP, and the dashboard's Settings tab. They reach the build with its job
  (the claim's work), and are kept with the project (in Postgres, migration 58).

## Why

- A check made when someone looks costs nothing while nobody does, and the person adding a domain is the one waiting
  on it. A stored, periodic check would earn its keep only once something acts on it (an alert when a live domain
  stops pointing here, for instance), and can be added then.
- Asking DNS for the CNAME chain, not only the addresses, lets Weft say "points at Vercel" during a move and "points at
  production's name" before production runs anywhere, where a bare address lookup would say only "nothing" or "some
  address".
- Asking HTTPS of the address production is reached at, not of whatever the name resolves to, keeps the check from
  being a way to make the control plane connect anywhere a domain's owner likes.
- Carrying dashboard settings into the project makes an imported project build as it did on Vercel without a commit
  to its repository, which is what "most Vercel projects deploy with no edits" promises.

## Consequences

- A check reflects the control plane's resolver and network. A resolver that caches an old answer says `elsewhere` for
  as long as it caches it, as visitors' resolvers do; `WEFT_DOMAIN_RESOLVER` points the check at another.
- Listing domains waits for the checks: five seconds at most for a project whose domains' DNS does not answer, and four times that for one with a
  hundred (32 are checked together, see below).
- Decision 0064's "Apps do not move between servers yet" is out of date: moves came with decision 0071, and a drain
  names each domain on an A record that has to change.

## Changed 21 December 2026: a settings' dev command is asked about before it runs on a person's machine

`weft dev` runs the project's own dev command, where the repository names none, only once the person has said yes to it
with `--accept-command` (decision 0033, changed the same day). In a build the settings' commands run as before, in the
build's container.

## Changed 21 December 2026: a project has at most a hundred domains, and 32 are checked together

Nothing counted a project's domains, and reading them checked every one at the same moment, with sockets every team
shares. A project now has at most 100 (`weft_domain::MOST_DOMAINS`), counted in the store as one is added or moved to
it, under a lock for the project, so two adds racing for the last place give it to one; a project already over it
keeps what it has. A team's domains are checked 32 together at most, and every team's 256, so what one team has
checked is never what another waits for (`bins/control-plane/src/side_by_side.rs`, `team_turns.rs`); productions'
uptime checks take turns the same way (decision 0055). A check is let go of once it is too old to answer with.
ast-grep's `fan-out-without-a-most` refuses a `JoinSet`, or a spawn in a loop, anywhere else in the control plane.

## Changed 24 December 2026: what only shows a project answers with the last known verdict

Which address a project shows depends on whether its domain is verified, so `projects.list`, `projects.get`,
`deployments.list` and `uptime.get` each waited for a look at DNS whenever the last was older than twenty seconds: most
visits, for up to a few seconds where a domain's name server is slow. The verdict routes nothing there, only the words
on the page depend on it.

- **They answer with the last known verdict, however old**, and one older than twenty seconds has the domain looked at
  again on the side, in the team's turns. What that look finds, `unchecked` too, is in the next answer after it. So a
  domain taken off its record may be shown as a project's address for one more reading. What answers as they do
  (`projects.create`, `projects.update`, a promote, a rollback) does the same.
- **With no verdict they wait half a second at most**, for all of a call's domains together: where nobody has looked
  since the control plane started, where the verdict was let go of, and where production moved, since a verdict counts
  only for the address it was made against. After that the project shows its name on the platform's domain, and its own
  domain once the look is done.
- **`domains.list` and `domains.add` look as before**, as do a deploy and its dry run, the deploys a changed variable
  starts and the uptime loop: there somebody waits for that very answer, or something acts on it.
- **A verdict is let go of once nobody asked for it in a day**, and at once when its domain or its project is removed.
  Before, it went after twenty seconds.
- **Looks end in any order**, so each is numbered as it begins, and an older one never takes the place of a newer one's
  verdict; one begun before a domain was removed is not kept (`specs/tla/DomainLooks.tla`,
  `bins/control-plane/src/domain_verdicts.rs`). It stays one process's own: another control plane has its own verdicts.
