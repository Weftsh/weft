# 129. A build output route's conditions say which requests it matches

acme/visr's build (flows 127 and 128) adds, after the filesystem, routes with `has` and `missing`: one guarded by the
router's own `x-weft-function` header (to `/fn?forged=1`), one for a request with an `rsc` header (to `/fn?flight=1`), one
whose host must match `(?<app>[a-z]+)\.weft\.localhost` (to `/fn?site=$app`), `^/members$` answered 403 unless a `session`
cookie matches `[a-z0-9]+`, `^/beta$` for a query parameter `flag` equal to `on` (to `/fn?beta=1`), and `^/odd$` whose
condition's pattern, `(unclosed`, no regular expression engine reads. The function says the path and query it was given.

```sh
git -C /tmp/weft-e2e/work/visr push -q /tmp/weft-e2e/git/acme/visr.git main   # 7e96f93
ready visr     # one warning: routes: left out, as the router cannot read the pattern `(unclosed` of a condition of `^/odd$` (Opening parenthesis without closing parenthesis)
r visr.weft.localhost /blog-x                               # "Rendered by the function at /blog-x"
r visr.weft.localhost /blog-x -H 'rsc: 1'                   # "/blog-x?flight=1"
r visr.weft.localhost /whose                                # "/whose?site=visr": the host's group fills the destination
r visr.weft.localhost /members                              # 403
r visr.weft.localhost /members -H 'Cookie: session=Not-One' # 403: the value must match whole
r visr.weft.localhost /members -H 'Cookie: theme=dark;session=abc123'   # "/members"
r visr.weft.localhost '/beta?flag=on'                       # "/beta?beta=1&flag=on"
r visr.weft.localhost '/beta?%66lag=on'                     # "/beta?beta=1&%66lag=on": the name read decoded
r visr.weft.localhost '/beta?flag=off'                      # "/beta?flag=off"
r visr.weft.localhost /odd -H 'x-odd: (unclosed'            # "/odd": the route left out
r visr.weft.localhost /anything -H 'x-weft-function: fn'    # "/anything": never the forged route
r visr.weft.localhost /blog/hello                           # "Render 1 of /blog/hello (route isr)": flow 128's routes as they were
```

Last run 8 December 2026: every answer as written beside it, and the router's log named the route it left out. Four of
the domain's tests of the same shape fail with its condition loops taken out
(`a_route_matches_only_a_request_that_holds_what_it_must_have_and_lacks_what_it_must_not` among them).

## Last run

- Date: 2026-12-08
- Flow: A build output route's conditions apply as on Vercel (decision 0150): acme/visr's routes match only a request with an `rsc` header, a host whose name a group takes into the destination, a request with no valid `session` cookie (403), and a query parameter by its decoded name; a condition on the router's own header is never met by a visitor; a route whose condition cannot be read is left out and named on the deploy
- Result: Pass
