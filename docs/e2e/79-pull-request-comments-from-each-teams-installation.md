# 79. Pull request comments from each team's installation of the GitHub App

On a fresh stack (`tools/e2e/down.sh --wipe`, `repos.sh`, `up.sh`), which plays Weft's GitHub App (flow 23) and sets
no `WEFT_GITHUB_TOKEN`: the control plane says "private repositories are cloned and pull requests commented through the
GitHub App weft-e2e". The GitHub stand-in (`tools/e2e/github-prs.mjs`) takes a token the App was given only for the
repositories it covers and only if it writes pull requests, writes as `weft-e2e[bot]` with it, takes any other token as
the operator's (`weft-operator`), and lets only a comment's author edit it, as GitHub does. `deliver` below is GitHub's
delivery signed with the webhook secret, read from its file.

```sh
$W members add octocat        # then install the App on acme for "shop site" as octocat, signing in at the stand-in
$W projects create shop --repo acme/shop && $W deploy shop && ready shop
# push a feature/login branch to acme/shop, then:
curl -X POST 'http://127.0.0.1:4701/_pulls?repo=acme/shop&branch=feature/login&number=7'
id=$(psql -qAt postgres://weft@127.0.0.1:55432/postgres -c "select id from github_installations where account = 'acme'")
deliver push '{"ref":"refs/heads/feature/login","after":"<commit>",...,"installation":{"id":'$id'}}' && ready shop
curl http://127.0.0.1:4701/_comments
```

Pull request #7 had one comment, by `weft-e2e[bot]`, saying "Ready" at
`https://feature-login--shop.preview.weft.localhost` with its deployment and commit: the control plane had asked the
App's installation for a token that writes acme/shop's pull requests alone. Such a token reads no code here: the
stand-in serves a private repository's git only to a token asked for its contents. `counter`, made from acme/counter
(which the installation did not cover), with pull request #8 open from `feature/x`, got no comment, and the control
plane logged "Weft's GitHub App could not give a token for a pull request's comment", with `name=counter`,
`repo=acme/counter`, `error=GitHub said: There is at least one repository that does not exist or is not accessible to the
parent installation.` and `commenting="nothing"`. Started again with `WEFT_GITHUB_TOKEN=stand-in` (and its environment
otherwise as it was), a `pull_request` `synchronize` for #8 was commented by `weft-operator`, the log ending
`commenting="with WEFT_GITHUB_TOKEN instead"`, while #7's comment stayed one, by the App. With the App installed on acme again for `shop site counter`, the
next update of #8 added a comment by `weft-e2e[bot]` beside the operator's, which the App may not edit, and the one
after edited the App's, still two. `grep ghs_` over the control plane's and agent's logs finds nothing. Last run 6
December 2026.

## Last run

- Date: 2026-12-06
- Flow: Pull request comments from each team's installation of the GitHub App: no WEFT_GITHUB_TOKEN, the App installed on acme for shop and site; shop's `feature/login` pushed through that installation and pull request #7 commented once, as `weft-e2e[bot]`, with a token for acme/shop that writes pull requests (and reads no code), edited as the build finished; counter, from acme/counter, which the installation did not cover, commented nothing, the log saying why; started again with WEFT_GITHUB_TOKEN, counter's comment written by the operator's token and shop's still by the App; the installation widened to counter, the App writing its own comment and editing it from then on, the operator's left as it was; no token in any log
- Result: Pass (decision 0092)
