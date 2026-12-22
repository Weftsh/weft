# 0026: Remote images, never from a private address

Date: 2026-12-02. Status: accepted.

## Question

Decision 0022 optimised a deployment's own images and left `images.remotePatterns` and `images.domains`
warned about. Vercel optimises images from the hosts those name. Fetching a URL a deployment chose, from the
customer's server, is a request forgery risk: a pattern naming `169.254.169.254` (a cloud's metadata
service), `localhost` or the server's private network would make the router fetch what it must not. How are
remote images fetched, and what keeps that safe?

## Decision

- **Patterns are matched as Next.js matches them** (`weft_domain::remote_images`): `protocol` (any when
  absent), `hostname` with `*` for one label and `**` for one or more (`**.example.com` is not
  `example.com`), `port` (none named means the scheme's own only), `pathname` with `*` inside one segment
  and `**` across them (any when absent), and an exact `search`. A `domains` entry allows any URL on exactly
  that host. URLs with credentials in them, IPv6 literals and anything but `http` and `https` are refused,
  and so are protocol-relative ones (the router cannot know what the page used).
  Changed 21 December 2026: patterns are matched in one pass over the URL (`weft_domain::glob`), which branch patterns
  and `functions` patterns use too: at most a step for each piece of the pattern and each character. A `url` of more than
  3,072 characters answers 400, as in Next.js, and a pattern of more than 256 stops the deploy, as on Vercel.
- **Fetched through a port** (`ImageFetcher`), with an adapter of its own (`weft-adapter-fetch`, over hyper
  and rustls with the system's certificate authorities) and a fake, both passing one contract that tries
  the attack. The adapter's resolver looks each name up once and gives the connector only public addresses,
  so the connection goes to an address that was checked and a rebinding name gets no second lookup; a host
  written as an address is checked before anything is sent, since the connector does not resolve those.
  Loopback, private, link-local, shared (CGNAT), reserved and documentation space are refused, IPv4 written
  as IPv6 included. No redirect is followed, an original over 20 MB is refused, and a fetch has ten seconds.
- **Only images come from other hosts.** A remote original that is not a PNG, JPEG or WebP is refused (400):
  whatever it is would otherwise be served from the deployment's own address. The deployment's own SVG and
  GIF files still go out as they are.
- **Fetched once per revision.** The original is kept beside the optimised copies
  (`image-cache/<project>/<revision>/remote-<digest>.src`); a new deploy fetches it again.

## What this leaves for later

- Remote SVG (`dangerouslyAllowSVG`), AVIF and lossy WebP.
- The cache in the customer's bucket, shared by a project's servers, and pruned.
- Servers that reach the internet only through a proxy: the fetcher connects directly and does not read
  `HTTPS_PROXY`. Through a proxy, the proxy resolves the names, so the private-address rule needs a design of
  its own there (checked live: from such a server a public image answers 502, and private ones 403).
