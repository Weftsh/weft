# 128. A build output's route transforms change the request and the answer

acme/visr's build (flow 127) writes, as SvelteKit's Vercel adapter does, a first route `.*` that continues with four
transforms: `request.query` delete `__pathname`, `request.headers` set `x-kit-route: isr`, `response.headers` set
`x-served-by: kit`, and `response.headers` delete every key that starts `x-powered`. A route `^/docs/(.*)$` continues with
`request.path` set to `/inner/$1`. The render function sets `x-powered-by` and says which route header it was given; a
function at `/docs/[...]` says the path it was given.

```sh
git -C /tmp/weft-e2e/work/visr push -q /tmp/weft-e2e/git/acme/visr.git main   # 5f2ae62
ready visr
python3 -I -c 'import json,sys; print(json.load(open(sys.argv[1]))["warnings"])' \
  /tmp/weft-e2e/data-a/builds/<project>/<revision>.deploy.json            # []
r visr.weft.localhost /blog/hello -i                       # MISS, "Render 1 of /blog/hello (route isr)", x-served-by: kit, no x-powered-by
r visr.weft.localhost /blog/hello -i                       # HIT
r visr.weft.localhost '/blog/other?__pathname=/blog/hello' -i     # MISS, "Render 2 of /blog/other"
r visr.weft.localhost '/blog/hello?%5F%5Fpathname=/blog/other' -i # HIT, "Render 1 of /blog/hello"
r visr.weft.localhost /blog/other -i                       # HIT, "Render 2 of /blog/other"
r visr.weft.localhost /blog/fresh -H 'x-kit-route: from-the-visitor'   # "(route isr)": the visitor's header replaced
r visr.weft.localhost /docs/start                          # "Rendered by the function at /inner/start"
r visr.weft.localhost '/docs/start?x=1'                    # "/inner/start?x=1"
r visr.weft.localhost / -i                                 # index.html, x-served-by: kit
```

Last run 8 December 2026: every answer as written beside it. Without the transforms, the router's test of the same
shape (`a_visitors_own_pathname_never_picks_the_page_kept_or_rendered`) answered the forged `?__pathname=` with another
page's kept render (a HIT): a visitor could pick which page of the route was kept and answered.

## Last run

- Date: 2026-12-08
- Flow: A build output's route transforms apply as on Vercel (decision 0149): acme/visr's first route takes a visitor's own `__pathname` away (by its name, and percent-encoded), sets a request header the function reads over a visitor's own, sets a response header on functions and files alike and deletes those that start `x-powered`; a route sets the path its function is given; the deploy warns of nothing
- Result: Pass
