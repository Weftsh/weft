# 2228: The control plane's calls to its vendors go by the authorities its operator named too

Date: 2026-12-30. Status: accepted. Takes 2001's rule to the control plane. Beside 0111.

## Question

A control plane somebody hosts behind a proxy that opens every HTTPS connection, and shows a certificate of its own, could
not sign anybody in: its clients for GitHub trusted Mozilla's authorities alone. Should its calls to vendors go by
`SSL_CERT_FILE`, as the agent's calls to the control plane do (2001)? More hangs on it here: one server's calls carry that
server's secrets, and these carry every team's.

## Decision

1. **Yes, by the agent's rule**: Mozilla's authorities, and only where those refuse a certificate, the ones in the named
   file. That is known before anything of a call is sent, so no call arrives twice by it (`weft_reach::Trust`).
2. **One `Trust`, made as the control plane starts** (`bins/control-plane/src/trust.rs`), and an argument of every
   constructor that makes a vendor's client, so the compiler asks for it wherever one is made. GitHub's three clients take
   it now: sign-in, the App and pull request comments. Names in DNS and the clouds follow in #2232, and Stripe, Vercel,
   Web Risk and PostHog in #2233.
3. **Checking is never turned off.** Another authority's certificate, or one for another name, is refused, and a redirect
   is still never followed (0111).
4. **A file that cannot be read stops no call to a vendor that Mozilla's authorities are enough for.** Where they are not,
   the error names the file. How the control plane starts does not change: a file that yields no certificate stops the
   start, because the uptime checks go by that file alone.
5. **It says so**: one line as it starts, with the file, and one warning the first time a call needed the named authorities.

## What whoever holds that authority can do

Whoever holds the named authority's key and stands between the control plane and its vendors:

- **reads** sign-in codes, the GitHub OAuth app's secret, the tokens of people and of the App's installations, and, once
  #2232 and #2233 are in, the operator's and the teams' keys for the other vendors;
- **changes the answers**, and so who GitHub says is signing in. They can be anyone, on any team. On a control plane with
  many teams this is every team, not one server.

## Why that is the operator's to choose

Only the operator writes the control plane's settings, and whoever can write them can already point `WEFT_GITHUB_URL` at a
GitHub of their own and read the database's key. Naming the file gives nobody a new power; it says that the operator trusts
whoever runs the proxy with all of the above. Nothing changes where no file is named. The guide says it before it says how.

## What does not change

- **Webhooks, uptime checks and custom domains' certificates** go by the file **alone**, in place of the system's
  authorities, as they did. A file with only the proxy's authority in it would have them refuse everybody else's
  certificates, so the guide has the operator put that authority behind a copy of the system's bundle.
- **Calls to hosts a team names** (buckets, servers over SSH) trust what they trusted.
- **Mail** has a setting of its own, `WEFT_SMTP_CA` (0100).

## What it costs

A control plane that had the variable set for its uptime checks takes GitHub's certificate from that file too from now on,
where Mozilla's authorities refuse it. The start's line and the warning are there for that operator. Where a sign-in fails
because both refuse, the page it ends on gives the error, and so the file's path, to whoever was signing in: the path is no
secret, and the first person to meet that page is most often the operator.

## Not chosen

- **A setting of its own**: the operator would have two files to name for one proxy, and one without the other is the fault
  this mends.
- **The named authorities in place of Mozilla's**, or **the system's store**: for the reasons in 2001.
