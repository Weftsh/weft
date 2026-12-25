# 44. The whole product from the browser, as a new team

Driven by hand in Chromium (Playwright, a browser profile kept between steps, every console error and failed request
noted), against the stack with open sign-up, the site's build served on :4321 and moto as the bucket. Someone new,
monalisa, starts at the site and does everything from the dashboard; their server is a second agent (its own data folder)
whose router answers on 127.0.0.1:8081, as the install script gives one whose ports 80 and 443 are taken. Browsers
resolve `*.localhost` to this machine, so `http://mona-shop.weft.localhost:8081` reaches their router.

The site's "Deploy with GitHub" led to sign-in; signing in as monalisa made them a team of their own. Servers: connected
`deploy@127.0.0.1:2222`, the form closed saying to add Weft's key and install from the server's row, and the row showed
the command once; their agent, started with the token from the install script, showed online. Storage: connected
`mona-weft` under `weft`, the form closed with the check's result, and the secret was in no field. Projects: making
mona-blog from `acme/shop` opened its page 68 ms after Deploy was pressed, and it was Ready in production at
`mona-blog.weft.localhost` 2.6 s after; mona-shop's variable `GREETING` reached the app on the next deploy, the page never
showing its value. Its `feature-chat` preview sent a visitor to the GitHub stand-in and, signed in as monalisa, back to
`:8081` and the app ("shop v2-chat greeting=hello-from-the-dashboard"), kept on a reload; mallory was refused in plain
words. Roll back took one click and promote the next, each in the activity log; a domain added said where to point its
DNS; Logs followed new lines live; Metrics showed the requests, p95 and memory; Access and Settings read their state in a
sentence each. A token for mona-shop was shown once and gone after a reload. A Hetzner account (the stand-in) made a
server, shown provisioning, destroyed after typing its id. Importing `storefront` from Vercel made mona-store and named
what it left behind. hubot, a second new team with no server, made hubot-site and landed on its page waiting: "no
server yet: connect one, and the build starts on it". Every page at 1280 and 390 px wide (deviceScaleFactor 2): nothing
scrolled sideways and no console errors, but for the 401 the session check gets before sign-in.

Four faults found, each fixed with a test that failed for it first: the preview's sign-in sent the browser back without
the router's port, to an error page; the server, bucket, cloud and deploy forms stayed open beside an answer the page
showed anyway (the add-key command twice); making a project did not deploy it; and a team with no server was told to
label one. Still open, for the maintainer: no way to remove a server connected over SSH (`servers.destroy` is for cloud
servers), a domain's answer names no record (`CNAME` to production's name, or `A` to its server), the production branch
is always `main`, and builds run outside any container, as the agent's user. Since closed: builds in containers (flow
45), removing a server (flow 46), a domain's record (flow 47) and each project's production branch (flow 48). Last run
4 December 2026.

## Last run

- Date: 2026-12-04
- Flow: The whole product from the browser, as a new team: the site's call to action, sign-up with GitHub, a server connected and its agent online, a bucket, a project made and deployed from one form to a live URL, a variable, a protected preview signed into on a router on its own port and refused to someone else, roll back, promote, a domain, logs, metrics, access, settings, a token shown once, the activity log, a cloud account's server made and destroyed, an import from Vercel; a team with no server told to connect one; every page at 1280 and 390 px
- Result: Pass, after four fixes (a preview's sign-in that lost the router's port, forms left open beside their answer, a project made but not deployed, a team with no server told to label one)
