# 2119: A release publishes itself to the MCP registry, with no program that is not ours

Date: 2026-12-29. Status: accepted. Holds to 0215; adds to 0213.

## Question

Weft is on the official MCP registry as `sh.weft/weft`, put there by hand at 0.1.35. The registry's own tool,
`mcp-publisher`, signs in with the key whose public half is in `weft.sh`'s TXT record. Whoever has that key can point
`sh.weft/weft` at another server, and people's assistants would sign in there. 0215 gives no key to code we did not
write. How does each release publish itself?

## Decision

**The release signs with openssl and calls the registry with curl** (`tools/lib/mcp-registry.sh`); the maintainer chose this
over an exception to 0215 for a pinned `mcp-publisher`. It is three calls: `POST /v0.1/validate`, `POST /v0.1/auth/dns` with
the time and its signature, which gives a token that soon ends, and `POST /v0.1/publish`. The price is that we follow the
registry's API ourselves: when it changes, this job turns red and nothing else does.

- **`server.json` at the root is the entry.** Its `version` is set by the release, so the one in the file means nothing.
- **A job of its own that no job needs**, after `publish`. A registry that is down leaves the GitHub release, the Mac files
  and npm as they are. The job is red, and stays so until a person starts it again, which can be done on its own, once the
  registry answers.
- **The key** is `MCP_REGISTRY_PRIVATE_KEY` in the `release` environment, which `main` alone reaches. It is given to the one
  step that signs, and neither it nor the token is ever an argument of a program, which any process could read.
- **A version the registry already has passes**, and is left as it is: the registry takes each one once. The job asks before it
  signs in, and again after a refusal, since the answer to a try that worked may have been lost.
- **No prerelease and no rehearsal**: the registry shows everyone the newest version.

## If the key gets out

Put a new public half in the TXT record, which ends the old key, and the new seed in the environment. Then release a new
version, higher than whatever somebody else published, so that the newest entry is ours again.
