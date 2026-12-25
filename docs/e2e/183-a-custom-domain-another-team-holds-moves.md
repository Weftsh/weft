# 183. A custom domain another team holds moves to the team that proves it

A domain another team's project holds is refused with the TXT record that proves it is the asker's: `_weft.<domain>`,
`weft-verify=` and 32 hex characters of an HMAC of the team and the domain under a key derived from the secret key.
Added again with the record in place, it moves by one compare-and-set from the project that held it (decision 0182).
A control plane on Postgres with a second team made as in flow 17, its resolver the DNS stand-in on :5364:

```sh
O() { WEFT_TOKEN=$(cat other-token) weft "$@"; }            # octocat, team_other
dns() { curl -s --noproxy '*' -XPOST http://127.0.0.1:4718/_stand-in/records -d "$1"; }
O projects create theirs --repo other/theirs && O domains add theirs www.shop.example.com
weft domains add shop www.shop.example.com                  # exit 6: "... TXT _weft.www.shop weft-verify=... for example.com"
dns '{"name":"_weft.www.shop.example.com","txt":["v=spf1 -all","weft-verify=<the value shown>"]}'
weft domains add shop www.shop.example.com                  # added; theirs has none; octocat's activity: "moved ..."
O domains add theirs www.shop.example.com                   # exit 6, another value: the operator's record proves nothing
dns '{"name":"_weft.www.shop.example.com","servfail":true}' && O domains add theirs www.shop.example.com   # exit 7
# restarted with a new WEFT_SECRET_KEY, the old one as WEFT_SECRET_KEY_BEFORE: a new value is shown, and works
```

Last run 11 December 2026: see below.

## Last run

- Date: 2026-12-11
- Flow: A custom domain another team holds moves to the team that proves it (decision 0182): this build's control plane on a database of its own on a throwaway Postgres (`WEFT_SECRET_KEY` set), its resolver the DNS stand-in (`tools/e2e/dns.mjs`, which now answers TXT records), and a second team, `team_other`, made as in flow 17 (a member `octocat` and a personal token in Postgres). octocat's `theirs` added `www.shop.example.com`; the operator's add to `shop` exited 6, "www.shop.example.com belongs to a project of another team. If the domain is yours, make the record TXT _weft.www.shop weft-verify=1679…f8f4 at the DNS provider for example.com, then add it again: it moves to shop", and the stand-in had been asked TXT for `_weft.www.shop.example.com`. Asked again, the same value; with a TXT set holding `v=spf1 -all` and another `weft-verify=` value, refused the same. With the value shown beside `v=spf1 -all`, the add succeeded: `shop` listed the domain, `theirs` none, the row in `domains` named `shop`, and octocat's `activity` read "weft: moved www.shop.example.com from theirs to a project of another team / that team proved in DNS that the domain is its own: _weft.www.shop.example.com holds its proof (decision 0182)", naming neither `shop`'s team nor the operator; the operator's log showed only its own add. octocat adding it back with the operator's record in place exited 6 with another value (`7b3f…70fb`); with the stand-in answering SERVFAIL for the name, 7, "... DNS could not be asked for the record TXT _weft.www.shop weft-verify=7b3f…70fb that proves it is yours: the resolver answered Server Failure", the domain still `shop`'s. `blog`, the operator's own other project, was refused "already belongs to shop: remove it there first". Restarted with a new secret key and the old one as `WEFT_SECRET_KEY_BEFORE`, octocat's record made before the change proved nothing and a new value was shown (`0852…f876`); with that one made, the domain moved to `theirs`, and the operator's log said it moved from `shop`
- Result: Pass
