# 2001: The agent goes by the roots its operator named for the control plane too

Date: 2026-12-29. Status: accepted. Adds to 0069. Beside 0041, 0176, 0180 and 0181.

## Question

Some networks send every HTTPS connection through a proxy that opens it and shows a certificate of its own. An operator
names that proxy's authority in `SSL_CERT_FILE`, in `/etc/weft/agent.env`, and builds and releases go by it (0069). The
agent's calls to its control plane trusted Mozilla's authorities alone, so such a server never came online. Should they go
by that file too? A release is checked against Weft's signature whatever it came through. What the control plane answers
is trusted for the connection it came over.

## Decision

1. **Yes, besides Mozilla's authorities, and only where those refuse the certificate.** The call is then made once more, by
   the named ones alone. Nothing of it was sent before: a certificate is judged before the first byte of a request. A call
   that fails for any other reason is not sent again by this.
2. **One rule for every call to the control plane**: claims, reports, logs, folders and the agent's own lines all go through
   the one client that `bins/agent/src/client_trust.rs` makes with the shared one (`crates/reach`).
3. **A file that is missing or cannot be read stops no call that Mozilla's authorities are enough for.** Where they are not,
   the error says why each refused, Mozilla's first, and names the file. After a refusal the file is read again at the
   next call, so a mended one needs no restart. (An agent whose builds fetch their own runtimes still does not start
   without a readable file, as 0069 says.)
4. **Checking is never turned off.** A certificate of another authority, or for another name, is refused.
5. **The agent's log says so**, once after each start, when a call first arrives by the named ones: the file may have been
   named for releases alone, before this decision, and whoever holds that authority can read more now.

## What a proxy that reads these calls can see and change

Whoever holds the named authority's key and stands between the server and its control plane:

- **reads** the server's key, the variables of the apps placed there, the passwords of its services, the tokens that read
  a repository for an hour, the secret key of the team's bucket, uploaded folders, and the apps' logs;
- **changes the answers**, and so what the server builds, runs and routes: in effect, it runs code there, as the control
  plane can;
- **may take a server's place at its install**: the install key is bound to the first key pair that calls with it (0181),
  and a proxy that calls first is that one. The agent is then refused, which shows.

It cannot sign a call as a server whose key is bound, only send one it read again, as it is, for five minutes (0181). It
cannot give the server a program that is not Weft's in place of the agent (0069).

Naming the file gives nobody on the server a new power: it is root's to write, and whoever can write it can already point
`WEFT_CONTROL_PLANE` anywhere. It trusts whoever runs the proxy, with all of the above. The guide says so.

## Not chosen

- **The named authorities in place of Mozilla's**: a bundle that lacks the control plane's would take a working server
  offline.
- **A setting of its own**: a server behind such a proxy needs both, and one without the other is the fault this mends.
- **The system's store**: it holds what a distribution or an administrator put there for other programs, and nobody said
  that Weft should go by it.
- **Remembering that the named ones were needed**: it saves a refused handshake a call, and would keep trusting the proxy
  first after it is gone.

## What this leaves

The agent's calls to the team's bucket go by the same rule: decision 2226 says how, and what the proxy can then do.
The `weft` command goes by it too, by the file its own environment names: decision 2231.
