# 2226: The agent goes by the authorities its operator named for the team's bucket too

Date: 2026-12-30. Status: accepted. Adds to 2001. Beside 0046, 0096, 0111 and 0227.

## Question

A server behind a proxy that shows a certificate of its own came online by the authority in `SSL_CERT_FILE` (2001), and then
failed at the team's bucket, which that proxy stands in front of too. Should those calls go by the file?

## Decision

1. **Yes, by 2001's rule**: Mozilla's authorities, and only where those refuse the certificate, the named ones. It holds
   for every call the agent makes to a bucket: builds, caches, services' backups, and a folder fetched by its signed URL.
   They go through the shared client (`crates/reach`), told whom to trust by `shelf::trust`.
2. **The bucket has a `Trust` of its own**, so its warning is logged once after each start, whether or not the control
   plane's was.
3. **Only the agent tells a store so** (`S3Store::trusting`). `S3Store::new` trusts Mozilla's authorities alone, the control
   plane's own calls to a bucket stay with those, and a store held to public addresses (0111) does so whatever it is told.

## What whoever runs that proxy can then do

- **Read** what the server sends and fetches there: builds, caches, uploaded folders, and services' backups, which are
  whole dumps.
- **Use a signed URL it read** until it runs out, for that one call on that one object: 15 minutes for the server's own
  calls, an hour for an uploaded folder. The bucket's secret key is not in these calls, only what was signed with it. It
  is in what the control plane answers, so a proxy in front of both has it (2001).
- **Change what the server gets, or what the bucket is sent.** A changed object is refused before any of it is used:

| Object | What refuses a changed one | What happens then |
| --- | --- | --- |
| A build, a cache | The control plane's seal on it (0227) | The build is made here from its commit (one from a folder fails); a cache is left out |
| An uploaded folder | The size and SHA-256 the control plane sends with the job (0096) | The deploy fails and says to deploy the folder again |
| A service's backup | The size and SHA-256 the control plane kept when it was made (`services/restoring.rs`) | The restore fails, and nothing of the dump is run |

All three hold as long as what the control plane says does not come through that proxy too. It can always hold an object
back, or say that one was kept that was not: a backup it swallowed is missed only when it is needed. And it can hand back
an older copy of a cache, a project's builds' or an app's, that was sealed before: a seal says what an object is, not that
it is the newest (0227).

## Not chosen

- **One `Trust` for all the agent's calls**: it warns once for all of them, and the control plane is always asked first, so
  nobody would be told of the bucket.
- **The control plane's calls to a bucket too**: that bucket is one a customer named, and the file an operator's.
