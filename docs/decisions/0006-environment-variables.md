# 0006: Environment variables are sealed at rest and captured per revision

Date: 2026-12-02. Status: accepted.

## Question

The PRD asks for environment variables "per environment, encrypted, pulled with `cli env pull`". How are
they kept, and when does a change reach an app?

## Decision

- **Sealed at rest.** The control plane seals each value with XChaCha20-Poly1305
  (`weft-adapter-crypto`) before any store sees it, under `WEFT_SECRET_KEY` (32 random bytes, hex). The
  project and the name are the associated data, so a sealed value moved to another project or name in the
  database never opens. Sealed bytes start with a version byte, so a later key rotation can tell old
  values apart. With a database the key is required; without one (everything in memory) a fresh key lives
  as long as the process.
- **Two environments.** A value is set for production (the production branch's builds), previews (every
  other branch), or both, with one value per name and environment.
- **Captured per revision, as on Vercel.** A build gets its environment's values when a server claims it,
  and that revision keeps them: a change applies from the next deploy, and a rollback runs with the values
  the old revision was built with. On the server the values sit beside the build in `<revision>.env.json`,
  readable by the agent's user only, outside anything the router serves.
- **Shown only when asked.** Listings name the variables and their environments, never values. `env pull`
  (and its MCP tool) prints them for whoever holds the API token. The dashboard never carries plaintext:
  edit and same-team copy stay name-only; `env.export` emails ciphertext and returns only a one-time key
  (decision 0200).
- **Never said back.** `weft env set` takes a value whatever it starts with (`-----BEGIN ...`,
  `--max-old-space-size=4096`), and one that is a flag of the command after `--`. What the command line's parser refuses
  after `weft env` it does not repeat, since any word there may be a value and a terminal or a CI log keeps what an error
  prints; and a word that cannot be a variable's name is refused before it is sent, for the same reason. A misspelt flag
  (`--dry-rn`) is refused, not set as the value (22 December 2026).

## Why

- A copy of the database, or a backup of it, gives an attacker nothing without the key, which never touches
  the database.
- Capturing values per revision makes a deploy reproducible and a rollback complete, which is what Vercel
  users expect.

## What this leaves for later

- Key rotation (re-seal every value under a new key, using the version byte). Since decision 0176, a control plane
  holds the key before or the next one beside its own and seals every value again under the one it uses.
- Per-server keys for the agent connection (decision 0003): until then the values cross it under the
  shared agent token, over HTTPS in production.
- A development environment for `env pull` on a laptop, and per-branch overrides.
