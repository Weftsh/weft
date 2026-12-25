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

**A deploy puts the two files in place** (`.github/deploy/front-door.sh`), as `/etc/nginx/weft/https-names.map` and
`/etc/nginx/weft/http-names.conf`, a folder nginx does not read by itself. The server's own configuration includes them, a
line the maintainer writes there once, by hand. Until it does, the files are laid down and the deploy warns that they are not
used.

- They go in before the Caddyfile, since Caddy gets a new name's certificate through the front door. When one changed,
  `nginx -t` has to pass before nginx is reloaded. When it refuses, when the reload fails, or when nginx cannot say what it
  includes, the previous files stay or are put back, and the deploy stops with nothing else changed.
- A deploy that is put back puts them back with the rest, the same way from `install.sh` and from `deploy.yml`. A file that
  was not there before is taken away, unless nginx includes it: nginx does not start with an included file gone.
- What nginx says is never in the deploy's log, which is public, and would name whatever else the server has. It is in
  `/var/lib/weft-deploy/nginx.log`, which only root can read, and the log says so.
- Then every name in `https-names.map` is asked for live, and one that does not answer puts the deploy back.

## Not chosen

- **The whole nginx configuration in the repository**: public, for the reason above.
- **The two files written from the Caddyfile at deploy time**: a slip in what reads the Caddyfile would then change the front
  door with nobody having seen the lines. Here they are in the pull request, and the same slip is a red check.
- **A wildcard, `*.weft.sh`, for Caddy to sort out**: a name would be passed on that has no site and no certificate, and
  nothing would say which names there are.
