# 0125: Each port's contract runs against its real vendor on demand, in a workflow of its own

Date: 2026-12-08. Status: accepted.

## Question

Every port has a contract suite in `weft-testkit` that its fake and every adapter pass unchanged, and on every push
the adapters pass it against stand-ins: moto for S3, a `russh` server of the test's own for SSH, in-process servers
for the clouds, DNS providers, Stripe, GitHub and the rest. A stand-in answers as its author understood the vendor,
so a vendor that behaves otherwise (a refusal with another code, a listing in another order, a key its server will
not take) passes on every push and fails on a customer's server. The PRD's quality gates have "real-vendor contracts"
run on demand, never on a push, with the maintainer's own accounts. How do they run, against what, and how does a run
stay out of a real account's way?

## Decision

- **A workflow of their own, `.github/workflows/vendors.yml`, started by hand** (`-f vendors="openssh bucket"`, or
  every vendor), never on a push and never scheduled, as the CI budget asks of anything that reaches a real vendor.
  They are not in `heavy.yml`: those suites need nothing but a runner, and these need the maintainer's accounts and
  secrets, and some spend money in them. A vendor whose settings are not in the repository's secrets fails, naming
  each secret it lacks; nothing is skipped.
- **The same contract, behind a cargo feature.** Each adapter's crate has a feature (`openssh`, `bucket`, `clouds`,
  `cloudflare`, `route53`, `posthog`) that adds a
  test module running the port's contract macro, unchanged, against the real vendor named by the run's settings. Off,
  nothing of it is built, so no gate and no developer's run reaches a vendor by accident.
- **A run never meets another, or a customer.** Each case works in a place of its own: under a prefix made for the run
  and the case in the bucket (`<WEFT_BUCKET_PREFIX>/<16 random hex>`), with keys made at run time for each case on the
  SSH server. What a run wrote is removed when it ends, whatever happened. The bucket's key holds Weft's own
  least-privilege policy (`weft storage policy`), so the contract proves a customer's key is enough.
- **OpenSSH needs no account.** Its job starts OpenSSH's own server on the runner, beside the runner's, with a user
  made for the run and a password made for it (masked, passed through pipes and the job's environment, never on a
  command line); each case sets its own `authorized_keys` over that password, then signs in with its keys.

## The first runs that passed

- OpenSSH 9.6 in this cloud sandbox, in a mount namespace of its own: the RemoteShell contract, 9 of 9 cases.
- On GitHub's runner (OpenSSH 10.2), the first run passed 8 cases and the ninth was refused at connect: the contract
  fails to sign in on purpose, and OpenSSH from 9.8 refuses an address for a while after a few failures
  (`PerSourcePenalties`; its log said `activating ipv4 penalty of 16 seconds for penalty: failed authentication`).
  The run's own address is exempt (`PerSourcePenaltyExemptList 127.0.0.1`), no other. A real vendor has policies a
  stand-in has not: read what the vendor logged before changing the contract. Run 47982370577 then passed 9 of 9.
- moto's server as the bucket: the ObjectStore contract, 11 of 11 cases, and 3 of the BlobStore contract's 6. moto
  checks no signature, so the other 3 (a URL refused once it has run out, for another method, or for another key) can
  pass only against a real bucket, which is what they are for.

## The clouds

`ComputeProvider`'s contract took an account rather than a token it knew (`weft_testkit::compute_provider::Account`):
the token, region and size come from the run, and every server a case makes is named and tagged
`weft-contract-<16 random hex>` (its addresses labelled so), never `weft`, so it meets no server of Weft's or of
another case. Each case removes what it made before it ends, and the account keeps what it made as it makes it, so a
case that fails half-way leaves a list behind. The jobs `digitalocean`, `hetzner` and `vultr` run it in a real
account, one case at a time (a new account may hold only a few servers at once), with a guard per case
(`crates/adapters/cloud/src/leftovers.rs`) that, however the case ended, removes its addresses, then its servers and any
server the provider lists under its tag, asking again for up to five minutes while the provider refuses (a server it
is still making may refuse to go), and names in the log whatever is still there. A test holds the guard against the
DigitalOcean stand-in on every push, and fails with its sweep of the tag taken out. No run has met a real cloud yet:
each needs the account's token as a secret, and its region and size as variables.

## DNS

`Dns`'s contract took a domain rather than publishing under `weft.test` (`weft_testkit::dns::Domain`): the stand-ins
and the fake keep `weft.test`, and a run against a real zone takes a domain of the run's own beneath one the
maintainer names (`c<16 random hex>.<WEFT_CLOUDFLARE_DOMAIN>`), which it gives the adapter as Weft's only domain. Both
adapters list and change only what is under the domains they were given, so a case sees nothing else in the zone,
not even another case's; each case ends by removing what it published and checking nothing is left. Its guard
(`weft_testkit::dns::Leftovers`) removes, however the case ended, every name and challenge value under the case's
domain, and names in the log what it could not. Tests hold the guard against both stand-ins on every push, with a
name beside the case's domain that it must leave, and fail with the guard taken out. Running the contract under such
a nested domain against the stand-ins found that it took for granted which of two challenge names sorts first, true
under `weft.test` alone: challenges come back in name order, and the contract now sorts what it expects. The jobs `cloudflare` and `route53` run it with what an
operator gives the control plane (a Cloudflare token with Zone → DNS → Edit; a Route 53 key allowed the three calls
self-hosting names), one case at a time. No run has met a real zone yet: each needs its credentials as secrets and its
domain as a variable.

## Analytics

`Analytics`'s contract sends its events by `weft-contract`, dated 1970, so a real project's can be found and left out;
it was `team_1`, which reads like one of Weft's own teams. The job `posthog` runs it with a project's API key, at
`WEFT_POSTHOG_HOST` when that is set, as the control plane reads them. PostHog answers a batch before it ingests it, so
the run proves what Weft sends is taken (its host, path, body and key), not what PostHog makes of the events. Tried
against a server on this machine that checks each of those and answers as PostHog does: both cases pass, one batch of
two events sent. No run has met PostHog yet: it needs the key as a secret.

## Consequences

- Some contracts drive the vendor through doors only the stand-in has: Stripe's payments and a subscription's standing
  (`StripeHost::pay`, `set_status`, `expire`), GitHub's sign-in (a browser), an App's installation (made on GitHub's
  site), the mail a relay delivered (`Inbox`), Web Risk's listings and a Vercel project's fixtures. Each needs a way
  in before it runs against the vendor (Stripe's test clocks and test cards, a mailbox the run can read, Google's own
  test URLs), recorded here as each lands.
