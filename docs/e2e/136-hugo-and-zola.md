# 136. Hugo and Zola

A Hugo or Zola site needs no `package.json` (decision 0157): the server fetches the program from GitHub's releases,
checks it, and keeps it as it keeps Node. This sandbox cannot reach GitHub's release downloads, and installing what
Ubuntu's own Hugo needs to run was refused, so the releases are a stand-in GitHub in a folder (as in
`specs/features/site-programs.feature`): each archive holds a `hugo` or `zola` that writes the site's index into
`public/`, saying which release ran. The real programs are built with by the conformance suite's Hugo and Zola entries
on a GitHub runner.

```sh
# /tmp/weft-e2e/gh/github/gohugoio/hugo/releases/download/v0.139.0/: hugo_extended_0.139.0_linux-amd64.tar.gz and
#   hugo_0.139.0_checksums.txt (its sum, and a line for another archive); v0.140.0/: an archive changed after its sum
# /tmp/weft-e2e/gh/github/getzola/zola/releases/download/v0.21.0/zola-v0.21.0-x86_64-unknown-linux-gnu.tar.gz
# /tmp/weft-e2e/gh/github-api/repos/getzola/zola/releases/tags/v0.21.0 (its digest) and v0.15.0 ("digest": null)
WEFT_GITHUB_RELEASES=file:///tmp/weft-e2e/gh/github WEFT_GITHUB_API=file:///tmp/weft-e2e/gh/github-api weft-agent ...
$W projects create vhugo --repo acme/vhugo         # hugo.toml (baseURL) and content/_index.md, nothing else
$W env set vhugo HUGO_VERSION 0.139.0 && $W deploy vhugo
$W deployments list vhugo && $W deployments logs vhugo <rev> && r vhugo.weft.localhost /
ls /tmp/weft-e2e/data-a/toolchains/hugo/0.139.0/bin
$W projects create vzola --repo acme/vzola         # config.toml (base_url) and content/_index.md
$W env set vzola ZOLA_VERSION 0.15.0 && $W deploy vzola
$W env set vhugo HUGO_VERSION 0.140.0              # deploys production again
$W env set vzola ZOLA_VERSION 0.21.0 && $W deploy vzola
$W env set vzola ZOLA_VERSION latest
```

Last run 9 December 2026: vhugo said "runs on Node 26.14.0 with npm and Hugo 0.139.0", its log "Hugo 0.139.0, fetched
from /tmp/weft-e2e/gh/github" then `$ hugo --gc`, run in `/weft/build`, and it served "Hello from Hugo on Weft"; the
server kept `toolchains/hugo/0.139.0/bin/hugo` alone, not the archive's README. vzola at 0.15.0 failed with "Zola 0.15.0
cannot be checked: GitHub keeps no digest of zola-v0.15.0-x86_64-unknown-linux-gnu.tar.gz and Weft pins no sum of it",
and nothing of it was kept. Hugo 0.140.0 failed with "hugo_extended_0.140.0_linux-amd64.tar.gz does not match
hugo_0.140.0_checksums.txt", nothing of it was kept, and production went on serving 0.139.0's revision. vzola at 0.21.0
ran `zola build` and served "Hello from Zola on Weft", saying "with npm and Zola 0.21.0". With `latest` it failed with
"ZOLA_VERSION is `latest`, which is not a version: Weft reads a release as three numbers, as 0.19.1", and production
kept 0.21.0.

## Last run

- Date: 2026-12-09
- Flow: Hugo and Zola (decision 0157): acme/vhugo, a `hugo.toml` and content with no `package.json`, deployed with `HUGO_VERSION=0.139.0` builds with the Hugo fetched from a stand-in GitHub, checked against its release's sums, keeps it on the server and serves `public`; acme/vzola with `ZOLA_VERSION=0.15.0` (no digest, no pin) is refused saying why and keeps nothing, with `0.21.0` builds checked by GitHub's digest, with `latest` is refused as no version; Hugo 0.140.0 whose archive no longer matches its sums fails and production keeps 0.139.0
- Result: Pass
