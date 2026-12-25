# 165. The secret key changed at the control plane

A change of `WEFT_SECRET_KEY` (decision 0176), as far as the control plane goes today: what it seals, opened and sealed
again across its three phases. On `up.sh`'s Postgres (`:55432`), a database of its own (`CREATE DATABASE rekey`), with
`OLD` and `NEW` each `openssl rand -hex 32`, start `weft-control-plane` with `WEFT_DATABASE_URL` naming that database and,
each time from a stop (SIGTERM):

1. `WEFT_SECRET_KEY=$OLD`: make a project (with an `Idempotency-Key`), set a variable, read it back with `GET
   /v1/projects/<project>/env/values/production`.
2. `WEFT_SECRET_KEY=$OLD WEFT_SECRET_KEY_NEXT=$NEW`: it names both keys and reads the variable.
3. `WEFT_SECRET_KEY=$NEW WEFT_SECRET_KEY_BEFORE=$OLD`: it counts what is under the key before, its pass says what it
   sealed again, and the variable reads back. Started so again, nothing is left.
4. `WEFT_SECRET_KEY=$NEW`: settled; the variable reads back.
5. `WEFT_SECRET_KEY=$OLD`: it does not start, and says how many values it cannot open and which variable would. With
   `WEFT_SECRET_KEY_LOST=1` it starts, and reading the variable says it does not open.

Then a server's key and an app's, with curl standing in for the agent, on a fresh database:

6. `WEFT_SECRET_KEY=$OLD`: connect a server (`POST /v1/servers`), take `WEFT_AGENT_TOKEN` from its install script, deploy,
   and claim the build with it (`POST /v1/agent/claim`); `SELECT id, keyed FROM servers` and `SELECT id, app_key FROM
   revisions` say which key each holds.
7. `WEFT_SECRET_KEY=$NEW WEFT_SECRET_KEY_BEFORE=$OLD`: a claim with the old key answers with `x-weft-server-key`; a claim
   with that key answers without it, and the server's record follows each call. A new deploy's build records the new key;
   the first revision keeps the old.
8. `WEFT_SECRET_KEY=$NEW`: the old server key is refused (401), the handed one taken.

Then a real agent, on a fresh database, started (`umask 022`, a short data folder in `/tmp`) with `WEFT_SERVER_ID` and
the `WEFT_AGENT_TOKEN` its server's install script names, and left running while the control plane restarts:

9. `WEFT_SECRET_KEY=$OLD`: `servers.keyed` comes to the old key's id; no `server-key` in the agent's data folder.
10. `WEFT_SECRET_KEY=$NEW WEFT_SECRET_KEY_BEFORE=$OLD`: `keyed` comes to the new key's id, and `server-key` holds the
    handed key, mode 0600.
11. `WEFT_SECRET_KEY=$NEW`: the server stays online; restart the agent, and `GET /v1/servers` shows it seen since. The
    install's key alone is refused there (401).

Then a router, on a fresh database, with curl as the agent: connect a server, allow share links (`POST
/v1/projects/<project>/access/allow` with `share-links`), deploy a branch, claim and report its build, put an
`index.html` and a `.deploy.json` where the router reads that revision's build, make a share link (`POST
/v1/projects/<project>/share`), and start `weft-router` with `WEFT_DATA_DIR` on that folder. Before each step's visit,
`GET /v1/agent/routes?server=<id>` with the server's key (the one it was handed, once it is) and write the answer to
the folder's `routes.json`; a visit is the link with the preview's `Host`, then `/` with the cookie it set:

12. `WEFT_SECRET_KEY=$OLD`: the table names `key` and no `keys`; the link opens the preview.
13. `WEFT_SECRET_KEY=$OLD WEFT_SECRET_KEY_NEXT=$NEW`: `keys` names both, the old first; the link opens it.
14. `WEFT_SECRET_KEY=$NEW WEFT_SECRET_KEY_BEFORE=$OLD`: `keys` names both, the new first; the link made before opens
    it, and so does one made now.
15. `WEFT_SECRET_KEY=$NEW`: one key again; the link made before is refused (401), the one made since opens it.

Then `weft secret-key status`, with `WEFT_TOKEN` the control plane's own, on a fresh database, with curl as the agent: connect
a server, set a variable, deploy production and claim and report its build with the install script's key, then at each
phase run it once (and once with `--json`):

16. `WEFT_SECRET_KEY=$OLD`: settled on the old key's id. A team's agent token is refused (exit 4).
17. `WEFT_SECRET_KEY=$OLD WEFT_SECRET_KEY_NEXT=$NEW`: accepting the next key, with what is still under the old.
18. `WEFT_SECRET_KEY=$NEW WEFT_SECRET_KEY_BEFORE=$OLD`: the server that has not called in and production's revision are
    listed, and it says to leave `WEFT_SECRET_KEY_BEFORE` set. Claim as the server with its key (handed a new one), then
    with that one; deploy production again and claim and report its build: nothing is left, and `may_end` is true.
19. `WEFT_SECRET_KEY=$NEW`: settled on the new key's id; `weft env pull` reads the variable back.

Started with no database and no key, it says the control plane keeps nothing past its own life.

Then `install/self-host.sh rotate-secret-key`, on a fresh database, run as root in a mount namespace of its own
(`unshare -m --propagation private`, a tmpfs on `/etc/weft` holding settings as the script writes them), with a
stand-in `systemctl` on `PATH` whose `restart weft-control-plane` stops the control plane it started and starts it again
from `/etc/weft/control-plane.env`, this build's `weft` on `PATH`, and curl calling in as the server every 2 s, keeping
any key it is handed and reporting what it claims. Set a variable and deploy production first; read which key each
setting holds by comparing, never printing:

20. With a `weft` from a release before the change on `PATH`: refused, the settings unchanged. An unknown command:
    refused.
21. Run it: `WEFT_SECRET_KEY` is a new key and `WEFT_SECRET_KEY_BEFORE` the old, every other line kept, mode 600; it
    names production's deployment and says to run it again.
22. Deploy production again, then run it again: it removes the key before and says the key is changed; `weft env pull`
    reads the variable back.
23. Add `WEFT_SECRET_KEY_NEXT` with a key of your own and restart: run it twice around a deploy, and that key is the one
    it ends on.

Last run 10 December 2026: see below.

## Last run

- Date: 2026-12-10
- Flow: The secret key changed at the control plane (decision 0176): this build's control plane on a database of its own on `up.sh`'s Postgres, restarted through each phase. On the old key alone it said "values are sealed and keys signed under the secret key 1aeb0e9c"; a project made with an idempotency key and GREETING=hello set. With `WEFT_SECRET_KEY_NEXT` it said "WEFT_SECRET_KEY_NEXT's key c9981655 is accepted beside it" and read hello. Switched (the new key, the old in `WEFT_SECRET_KEY_BEFORE`): it said "2 variables and 1 kept answer now" were under the key before, its pass said "sealed again under c9981655: 2 variables and 1 kept answer" once, and hello read back; started switched again, "no values now". On the new key alone: settled, hello. On the old key alone it did not start (exit 1): "2 variables and 1 kept answer are sealed under no key this control plane holds", naming `WEFT_SECRET_KEY_BEFORE`, `WEFT_SECRET_KEY` and `WEFT_SECRET_KEY_LOST=1`; with `WEFT_SECRET_KEY_LOST=1` it started, said they "stay as they are, unread", and reading GREETING answered "GREETING does not open". Both `_NEXT` and `_BEFORE` set: refused at start. Then servers and apps, curl as the agent: on the old key (4ef4961e) a server connected and its install script's key claimed a build, whose revision recorded `app_key` 4ef4961e (a new server's first call leaves `keyed` empty, its record made by that call; the next fills it). Switched to the new key (8b8a0d50): a claim with the old key answered 200 with `x-weft-server-key` and `keyed` read 4ef4961e; a claim with the handed key answered 200 with no header and `keyed` read 8b8a0d50; a second deploy's build recorded 8b8a0d50, the first revision still 4ef4961e. On the new key alone the old server key was refused (401), the handed one answered 200. Then this build's agent, started with its server's install-script key: on the old key (efbc52a1) `keyed` read efbc52a1 and no `server-key` was kept; switched to the new key (1cef2396), `keyed` read 1cef2396 and `server-key` held the handed key, mode 600; on the new key alone the server stayed online, and the agent, restarted, was seen again (`last_seen` after its restart) while the install's key alone was refused (401). The agent's log said nothing refused. Then this build's router, serving the routing table the control plane sent the server's key, written where it reads it: on the old key a share link for a ready preview (`feature--shop.preview.weft.localhost`) opened it (the link 303, then / 200), the table naming `key` ed25519:6d9c… and no `keys`; accepting the next key, the table named both, the old first, and the link opened; switched, both, the new (ed25519:8a50…) first, and the link made before opened, as did one made then; on the new key alone, one key again: the link made before was refused (401, "This preview is open to people who sign in") and the one made since opened. Then `weft secret-key status`, the operator's, on a database of its own with curl as the agent: settled on the old key (356fe76e) it said "Settled on the secret key 356fe76e: no change of it is under way", and the team's agent token was refused (exit 4, "only the control plane's operator"); accepting, "Accepting the next key 143e25bd beside 356fe76e ... (2 variables, 1 SSH key and 1 kept answer now)" and to switch every control plane to it; switched, after the start's pass had sealed those again, it listed the server that had not called in (srv_4pqdmv5dfcjv0jep, team_default) and production's revision given its key under the key before, and said "leave WEFT_SECRET_KEY_BEFORE set"; once the server had called in (handed its key, then a call with it) and production was deployed again and its build claimed and reported with the new key, "Nothing is left under the key before: remove WEFT_SECRET_KEY_BEFORE", `--json` `may_end` true with every list empty; on the new key alone, settled on 143e25bd, and `weft env pull` read GREETING=hello. A control plane with no database and no key said it "keeps nothing past its own life". Then `install/self-host.sh rotate-secret-key` as a self-hoster runs it, in a mount namespace of its own (`/etc/weft` a tmpfs, the machine's own left untouched, `systemctl` a stand-in that restarts this build's control plane from its settings, on Postgres), curl calling in every 2 s as the server's agent and building what it claimed: with the weft command of a release before the change it refused ("did not say where its secret key stands: upgrade Weft first", exit 1) and the settings were as they were; an unknown command was refused; run once, it switched (`WEFT_SECRET_KEY` a new key, `WEFT_SECRET_KEY_BEFORE` the old, the settings still mode 600 with a line of the operator's own kept), waited, and named production's deployment to deploy again, saying to run it again, exit 0; production deployed again (the agent handed its new key, the build reported 200), run again it carried on, said "Nothing is left under the key before: removing it", and left `WEFT_SECRET_KEY` the key it had switched to with no `WEFT_SECRET_KEY_BEFORE`, settled on 50ca89cc, `weft env pull` reading GREETING=hello; a change begun by hand with `WEFT_SECRET_KEY_NEXT` moved to that key the same way in two runs; the agent's key was taken at the end (200)
- Result: Pass
