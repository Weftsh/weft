# 130. vercel.json's conditions are judged as a build output's

acme/vcond is a static site (`public/`) whose vercel.json rewrites `/dashboard` to `/admin.html` for a `role` cookie
`{"eq": "admin"}` and to `/guest.html` otherwise, `/beta` to `/beta-on.html` unless an `x-opt-out` header matches
`(?:a|a)*(?!q)b`, and `/search` to `/found.html` for a query parameter `q s` with `{"pre": "we"}`. Before decision 0151 the
`eq` was dropped, so a `guest` cookie reached the admin page, and a header that made the `missing` pattern give up let
`/beta` through.

```sh
$W projects create vcond --repo acme/vcond && $W deploy vcond && ready vcond
r vcond.weft.localhost /dashboard -b role=admin             # "admin area"
r vcond.weft.localhost /dashboard -b role=guest             # "guest": the test is applied, not dropped
r vcond.weft.localhost /dashboard                           # "guest"
r vcond.weft.localhost /beta -H "x-opt-out: $(python3 -c 'print("a"*25+"c")')"   # 404: a value the pattern gives up on keeps the route away
r vcond.weft.localhost /beta -H 'x-opt-out: aab'            # 404
r vcond.weft.localhost /beta -H 'x-opt-out: zzz'            # "beta on"
r vcond.weft.localhost '/search?q%20s=weft'                 # "found": the name read decoded
r vcond.weft.localhost '/search?q+s=other'                  # 404
# a commit whose test is {"is": "admin"}:
$W deploy vcond && $W deployments list vcond   # failed: "vercel.json: `rewrites[0].has[0]` cannot be read: its value has a test Vercel does not name, `is`"; production still rev_2j34bv00vny80jvd
```

Last run 8 December 2026: every answer as written beside it. The route table's tests of the same cases
(`a_value_written_as_tests_applies_the_route_only_to_a_value_that_passes_them`,
`a_value_its_pattern_cannot_judge_in_time_never_lets_the_route_apply`, `reads_a_query_parameter_by_its_decoded_name_and_value`)
fail with the old reading put back: tests ignored, a pattern that gives up counted as a miss, names compared as sent.

## Last run

- Date: 2026-12-08
- Flow: vercel.json's conditions are judged as a build output's (decision 0151): acme/vcond's rewrite guarded by a `role` cookie `{"eq": "admin"}` answers only `role=admin` (a `guest` gets the fallback), a `missing` whose pattern a visitor's header makes give up never lets its route apply, a query condition finds `q s` by its decoded name, and a test Vercel does not name fails the deploy with where it is while production keeps serving
- Result: Pass
