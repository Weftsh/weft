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
- **The same contract, behind a cargo feature.** Each adapter's crate has a feature (`openssh`, `bucket`) that adds a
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
  stand-in has not: read what the vendor logged before changing the contract.
- moto's server as the bucket: the ObjectStore contract, 11 of 11 cases, and 3 of the BlobStore contract's 6. moto
  checks no signature, so the other 3 (a URL refused once it has run out, for another method, or for another key) can
  pass only against a real bucket, which is what they are for.

## Consequences

- The rest of the ports come next, each needing a change to its contract before it can meet a real account:
  `ComputeProvider` (its token, region, size and tag come from the run, every server it makes carries a tag of the
  run's own, never `weft`, and is removed when it ends; a run spends a few cents), `Dns` (a zone of the run's choosing,
  names of the run's own under it, removed when it ends) and `Analytics` (PostHog's capture answers alone).
- Some contracts drive the vendor through doors only the stand-in has: Stripe's payments and a subscription's standing
  (`StripeHost::pay`, `set_status`, `expire`), GitHub's sign-in (a browser), an App's installation (made on GitHub's
  site), the mail a relay delivered (`Inbox`), Web Risk's listings and a Vercel project's fixtures. Each needs a way
  in before it runs against the vendor (Stripe's test clocks and test cards, a mailbox the run can read, Google's own
  test URLs), recorded here as each lands.
