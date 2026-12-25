# 131. What a route's conditions capture fills it

acme/vcond's vercel.json (flow 130) adds a rewrite of `/team/:name` to `/teams/:team/:name.html` and a header rule
`x-team: :team for :name` on the same source, both for a `team` cookie given no value; a redirect of `/docs` to
`/docs/v:major?from=:host` for an `x-version` header matching `v(?<major>[0-9]+)` and a host matching
`[a-z]+\.weft\.localhost`; and a redirect of `/login` to `/signin?next=:next` for a `next` query parameter given no value.
acme/visr's build output (flow 129) adds `^/bound$`, for a `team` cookie, a host matching `[a-z]+\.weft\.localhost` and a
`next` query parameter, to `/fn?team=$team&host=$host&bound=$next`.

```sh
git -C /tmp/weft-e2e/work/vcond push -q /tmp/weft-e2e/git/acme/vcond.git HEAD:main   # e3249b2
$W deploy vcond && ready vcond
r vcond.weft.localhost /team/alice -b team=acme -i          # 200, "x-team: acme for alice", "acme alice"
r vcond.weft.localhost /team/alice                          # 404: no cookie, no rewrite
r vcond.weft.localhost /docs -H 'x-version: v3' -o /dev/null -w '%{http_code} %{redirect_url}\n'   # 307 .../docs/v3?from=vcond.weft.localhost
r vcond.weft.localhost /docs -H 'x-version: beta'           # 404
r vcond.weft.localhost '/login?next=%0D%0ASet-Cookie:%20x=1' -D - -o /dev/null   # 307, "location: /signin?next=%0D%0ASet-Cookie%3A%20x%3D1", no Set-Cookie
r vcond.weft.localhost '/login?next=/a%26b' -o /dev/null -w '%{redirect_url}\n'  # .../signin?next=%2Fa%26b
r vcond.weft.localhost /team/alice -b 'team=:name$1' -i     # 404, "x-team: :name$1 for alice": never filled again
git -C /tmp/weft-e2e/work/visr push -q /tmp/weft-e2e/git/acme/visr.git HEAD:main     # 670ce61
$W deploy visr && ready visr
r visr.weft.localhost '/bound?next=/a%26b%0D%0A' -H 'Cookie: team=acme'   # "/bound?team=acme&host=visr.weft.localhost&bound=%2Fa%26b%0D%0A&next=/a%26b%0D%0A"
r visr.weft.localhost '/bound?next=x'                       # "/bound?next=x": no cookie, no route
r visr.weft.localhost '/bound?next=x' -H 'Cookie: team=$host'   # "...team=$host&host=visr.weft.localhost&bound=x...": never filled again
```

Last run 8 December 2026: every answer as written beside it, and flow 130's answers unchanged. The nine tests of these
cases in the domain (`a_key_given_no_value_binds_the_value_it_holds_under_its_name`,
`a_key_given_no_value_fills_the_destination_by_its_name_over_a_segment_of_the_same_name`,
`a_header_rule_fills_its_names_and_values_only_once_something_is_captured` and the rest) failed before the change.

## Last run

- Date: 2026-12-08
- Flow: What a route's conditions capture fills it (decision 0152): acme/vcond's rewrite and header rule fill `:team` from a `team` cookie given no value, a redirect fills `:major` from a header's named group and `:host` from a host pattern, a `next` query value arrives escaped in `Location` (its CR and LF as `%0D%0A`), and a visitor's `:name$1` is never filled again; acme/visr's build output route fills `$team`, `$host` and `$next` the same way
- Result: Pass
