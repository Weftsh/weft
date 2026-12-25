# 0269: The front door's names are in the repository, and the rest of its nginx configuration is not

Date: 2026-12-24. Status: accepted. Adds to 0213.

## Question

nginx is the hosted Weft's front door: it splits port 443 by the name a client asks for, without opening the connection, and
passes port 80 on, both to Caddy on `127.0.0.1`. Which names it passes on was written only on the server. So a site added to
the Caddyfile passed every gate, was deployed, and could not be reached. Where are the names written, and what holds the two
together?

## Decision

The repository owns the names. `.github/deploy/nginx/https-names.map` has a line for each, for the `map` on
`$ssl_preread_server_name`, and `.github/deploy/nginx/http-names.conf` has them in one `server_name`, for port 80. nginx
includes both as they are.

`cargo xtask check` (`xtask/src/deploy_scripts_names.rs`) refuses a name that is not in both files, has no `https://` site in
the Caddyfile, or has no `http://` site there that sends it on to `https://`. Caddy holds the certificates, so a name without
a site has none. The files hold nothing else: no other directive, no default, no wildcard, no pattern, and no name outside
`weft.sh`. What nginx passes on can be read in them, and a pull request cannot change anything else about nginx through them.

**The rest of the nginx configuration stays on the server.** This repository is public. The names are public
anyway, in DNS and in their certificates; how a server is set up is not, and no gate here needs to know it.

These two files alone change nothing on the server: putting them there is a change of its own.

## Not chosen

- **The whole nginx configuration in the repository**: public, for the reason above.
- **The two files written from the Caddyfile at deploy time**: a slip in what reads the Caddyfile would then change the front
  door with nobody having seen the lines. Here they are in the pull request, and the same slip is a red check.
- **A wildcard, `*.weft.sh`, for Caddy to sort out**: a name would be passed on that has no site and no certificate, and
  nothing would say which names there are.
