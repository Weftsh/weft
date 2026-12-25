# 100. What the control plane reaches

A stand-in that answers every request with a 302 to a second port, which logs what reaches it, and a control plane
started by hand on 127.0.0.1:4790 (data in memory) with `WEFT_STRIPE_API` and `WEFT_VERCEL_API_URL` pointed at the
stand-in, the Stripe settings the stand-in values of the tests (decision 0111):

```sh
target/debug/weft-control-plane   # "billing is on, but Stripe could not be reached to check WEFT_STRIPE_PRICE: Stripe answered 302"
VERCEL_TOKEN=... weft import vercel shop   # exit 7: "Vercel: the host could not be reached: Vercel answered 302"
```

The second port's log stayed empty: no request followed the redirect. Then a throwaway `sshd` on 127.0.0.1:2224 that
lets root in by key, and a control plane without `WEFT_SSH_PRIVATE_ADDRESSES`:

```sh
weft --json servers connect 127.0.0.1 --port 2224 --user root   # its public key put in the sshd's authorized keys
weft servers install srv_51p2gza36petgeax   # exit 7: "could not reach the server over SSH: 127.0.0.1:2224: not at a public address"
```

The sshd logged no connection. The same with the control plane restarted with `WEFT_SSH_PRIVATE_ADDRESSES=1` (a new
server, since its data was in memory): the sshd logged the connection and accepted the key, and `install` exited 6,
"this server cannot run Weft yet: systemd is not running", as on this machine in flow 11.

Last, a control plane on its own database in the e2e stack's Postgres, its URL holding a password, with alerts mailed
through a relay whose URL holds another (a `/` and an `@` in it), Weft's names in Cloudflare with a token, GitHub's
and Hetzner's APIs and the resolver pointed at the stand-ins, and Web Risk and PostHog turned on. As it started it
logged:

```
the control plane reaches out to:
  127.0.0.1:55432: what it keeps (WEFT_DATABASE_URL)
  127.0.0.1:4701: GitHub's API: who signed in, Weft's GitHub App, pull request comments
  api.digitalocean.com:443: servers in a team's DigitalOcean account
  127.0.0.1:4702: servers in a team's Hetzner account
  api.vultr.com:443: servers in a team's Vultr account
  api.vercel.com:443: projects imported from Vercel
  127.0.0.1:4798: Weft's names in Cloudflare
  127.0.0.1:4709: alerts by email (WEFT_SMTP_URL)
  webrisk.googleapis.com:443: apps' addresses checked with Web Risk
  127.0.0.1:4797: product analytics in PostHog
  127.0.0.1:5354: custom domains looked up (WEFT_DOMAIN_RESOLVER)
and the addresses teams name, directly and never through a proxy:
  their buckets' endpoints, at public addresses only
  ...
```

`grep -c` found neither password (the relay's as written or percent-encoded), the Cloudflare token, the operator's
token nor the secret key anywhere in what it wrote. Last run 7 December 2026.

## Last run

- Date: 2026-12-07
- Flow: What the control plane reaches (decision 0111): with Stripe's and Vercel's API pointed at a stand-in that redirects every request elsewhere, the Stripe check at start and `weft import vercel` each reported the 302 and nothing reached the other host; a server at 127.0.0.1 refused over SSH ("not at a public address") with no connection in the sshd's log, then reached and signed in to with `WEFT_SSH_PRIVATE_ADDRESSES=1`; started on Postgres with passwords in its database and mail URLs and a Cloudflare token, the control plane logged the eleven hosts it reaches and the four kinds of address teams name, and none of its five secrets
- Result: Pass
