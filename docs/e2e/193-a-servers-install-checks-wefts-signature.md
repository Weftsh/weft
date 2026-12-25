# 193. A server's install checks Weft's signature

A server's first install used to check its release against `SHA256SUMS` fetched from the same place, so whoever
answered for that place could hand the server an agent of their own. The control plane now writes Weft's release key
into each install script, which checks `SHA256SUMS.sig` with it before it reads the sums (decision 0189). A control
plane built with a test key, a release served over HTTP, and the script's own release section run against it:

```sh
WEFT_RELEASE_PUBLIC_KEY=<hex> cargo build -p weft-control-plane -p weft-cli
weft servers connect 127.0.0.1 && weft servers install-script <id>   # fetch_release ... "<hex>", before tar -xzf
# the release as signed: went on; sums rewritten for another archive, or signed with another key: "is not signed with
# Weft's release key: nothing was installed"; no SHA256SUMS.sig: "has no SHA256SUMS.sig ..."; signed sums, other
# archive: "does not match ... SHA256SUMS"; a control plane built with no key: sums alone, and says so
```

Last run 13 December 2026: see below.

## Last run

- Date: 2026-12-13
- Flow: A server's install checks Weft's signature on the release (decision 0189): this build's control plane and weft command built with a test release key (openssl's Ed25519, `WEFT_RELEASE_PUBLIC_KEY`), in memory on 127.0.0.1:4790, `WEFT_RELEASES_URL` a release served over HTTP on 127.0.0.1:4791, signed as the Release workflow signs one. `weft servers connect 127.0.0.1`, then `weft servers install-script`: a script of 581 lines whose line 216 is `fetch_release "$release" "$archive" "$tmp" "<the test key>"`, the line before its `tar -xzf`, with `openssl` among its packages. The script's own release section and its lines from `tmp=` to that call, run in bash (nothing installed): Weft's release went on with the archive, `SHA256SUMS` and `SHA256SUMS.sig` fetched, exit 0; an archive of a mirror's own with sums rewritten to match it, the signature as it was, said "http://127.0.0.1:4791/v0.1.0/SHA256SUMS is not signed with Weft's release key: nothing was installed", exit 1, as did those sums signed with another key; with no signature at all, "http://127.0.0.1:4791/v0.1.0 has no SHA256SUMS.sig to check against Weft's signature: nothing was installed", exit 1; Weft's signed sums with the mirror's archive, "... does not match http://127.0.0.1:4791/v0.1.0/SHA256SUMS: nothing was installed", exit 1; Weft's release again, exit 0. The control plane built again with no key wrote `fetch_release ... ""`, which said "this control plane was built without Weft's release key: SHA256SUMS alone checks the release" and went on with Weft's release, and refused the mirror's archive against Weft's sums
- Result: Pass
