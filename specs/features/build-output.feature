Feature: Apps built for Vercel's Build Output API
  A framework's Vercel adapter (SvelteKit's, Astro's, Nuxt's) builds into `.vercel/output`: static files,
  Node and edge functions, and the routes between them. Weft serves that output as it is, on the server that
  built it, and runs the functions there; edge functions run under Node until workerd does, and the deploy
  says so (decision 0027). Middleware, as Next.js writes it, runs before the routes go on. A function's time
  limit, vercel.json's `maxDuration` or its own, holds it as Vercel's does (decision 0067). What it holds that
  Weft does not run yet is named on the deploy. A route that asks for a header, a host or a cookie (`has`,
  `missing`) matches only the requests that hold it, as on Vercel (decision 0150). A function its output gives to
  Bun (`runtime: "bun1.x"`) runs on Bun, fetched beside the package manager, and the others on Node (decision 0159).

  Background:
    Given the control plane is running
    And I ran `weft projects create shop --repo acme/shop`

  Scenario: A SvelteKit app built with its Vercel adapter serves its pages and runs its function
    Given the repository acme/shop is a SvelteKit app built with its Vercel adapter
    And a server is connected
    When I run `weft deploy shop`
    And the server takes its next job
    Then the server built it and reported back
    And the router on that server answers "shop.weft.test/" with "Home, prerendered"
    And the router on that server answers "shop.weft.test/about" with "About, prerendered"
    And the router on that server answers "shop.weft.test/blog/hello?page=2" with "Rendered by the function at /blog/hello?page=2"

  Scenario: A SvelteKit app on adapter-auto builds its Vercel adapter's output, since its build sees VERCEL=1
    Given the repository acme/shop is a SvelteKit app on adapter-auto
    And a server is connected
    When I run `weft deploy shop`
    And the server takes its next job
    Then the server built it and reported back
    And the router on that server answers "shop.weft.test/" with "Rendered by the function at /"
    And the router on that server answers "shop.weft.test/__data.json" with "Rendered by the function at /__data.json"
    And the router on that server answers "shop.weft.test/blog/hello?page=2" with "Rendered by the function at /blog/hello?page=2"

  Scenario: An edge function answers too, and the deploy says what runs it
    Given the repository acme/shop is a SvelteKit app built with its Vercel adapter, with an edge function at "api/geo"
    And a server is connected
    When I run `weft deploy shop`
    And the server takes its next job
    Then the server built it and reported back
    And `weft deployments list shop` says ".vercel/output/config.json: functions/api/geo.func: an edge function: run by Node"
    And the router on that server answers "shop.weft.test/api/geo" with "Edge at /api/geo"
    And the router on that server answers "shop.weft.test/blog" with "Rendered by the function at /blog"

  Scenario: A function that runs past the time vercel.json gives it is answered 504, and the others go on
    Given the repository acme/shop is a SvelteKit app built with its Vercel adapter, with a function at "api/stuck" that never answers, given 1 second in vercel.json
    And a server is connected
    When I run `weft deploy shop`
    And the server takes its next job
    Then the server built it and reported back
    And the router on that server answers "shop.weft.test/api/stuck" with status 504
    And the router on that server answers "shop.weft.test/blog" with "Rendered by the function at /blog"

  Scenario: A page an ISR function renders is kept and served again, each page of its route kept apart, whatever a visitor adds
    Given the repository acme/shop is a SvelteKit app built with its Vercel adapter, with its blog posts kept for 60 seconds
    And a server is connected
    When I run `weft deploy shop`
    And the server takes its next job
    Then the server built it and reported back
    And the router on that server answers "shop.weft.test/blog/hello" with "Render 1 of /blog/hello", which x-vercel-cache calls "MISS"
    And the router on that server answers "shop.weft.test/blog/hello" with "Render 1 of /blog/hello", which x-vercel-cache calls "HIT"
    And the router on that server answers "shop.weft.test/blog/other" with "Render 2 of /blog/other", which x-vercel-cache calls "MISS"
    And the router on that server answers "shop.weft.test/blog/hello?utm=mail" with "Render 1 of /blog/hello", which x-vercel-cache calls "HIT"
    And the router on that server answers "shop.weft.test/blog/other?__pathname=/blog/hello" with "Render 2 of /blog/other", which x-vercel-cache calls "HIT"

  Scenario: Middleware runs before the routes on the paths its matcher names: on with a header, rewritten, or answered
    Given the repository acme/shop is a SvelteKit app built with its Vercel adapter, with middleware
    And a server is connected
    When I run `weft deploy shop`
    And the server takes its next job
    Then the server built it and reported back
    And the router on that server answers "shop.weft.test/blog/hello" with "Rendered by the function at /blog/hello, greeted hello from middleware"
    And the router on that server answers "shop.weft.test/beta" with "About, prerendered"
    And the router on that server redirects "shop.weft.test/old" to "http://shop.weft.test/about"
    And the router on that server answers "shop.weft.test/blocked" with status 403
    And the router on that server answers "shop.weft.test/_app/version.json" with status 403
    And the router on that server answers "shop.weft.test/_app/immutable/start.js" with "start()"
    And the router on that server answers "shop.weft.test/" with "Home, prerendered"

  Scenario: A route matches only the requests that hold what it asks for, and fills the project's variables it lists
    Given the repository acme/shop is a SvelteKit app built with its Vercel adapter, with routes that ask for a header, a host and a cookie, and one that fills a variable
    And I ran `weft env set shop SITE_NAME acme`
    And I ran `weft env set shop OTHER never-filled`
    And a server is connected
    When I run `weft deploy shop`
    And the server takes its next job
    Then the server built it and reported back
    And `weft deployments list shop` says "left out, as the router cannot read the pattern `(unclosed` of a condition of `^/odd$`"
    And the router on that server answers "shop.weft.test/blog" with "Rendered by the function at /blog"
    And the router on that server answers "shop.weft.test/blog" sent with "rsc: 1" with "Rendered by the function at /blog?flight=1"
    And the router on that server answers "shop.weft.test/whose" with "Rendered by the function at /whose?site=shop"
    And the router on that server answers "shop.weft.test/members" with status 403
    And the router on that server answers "shop.weft.test/members" sent with "cookie: session=Not-One" with status 403
    And the router on that server answers "shop.weft.test/members" sent with "cookie: theme=dark; session=abc123" with "Rendered by the function at /members"
    And the router on that server answers "shop.weft.test/odd" sent with "x-odd: (unclosed" with "Rendered by the function at /odd"
    And the router on that server answers "shop.weft.test/named" with "Rendered by the function at /named?name=acme&other=$OTHER"

  Scenario: A function its output gives to Bun runs on Bun, fetched beside the package manager, and a Node function on Node
    Given Node 20.18.1, 22.11.0 (LTS) and 23.3.0 are published
    And Bun 1.3.4 is published, and is Bun's latest
    And the repository acme/shop is a SvelteKit app built with its Vercel adapter, with a function at "api/runtime" its output gives to Bun and one at "api/node" to Node
    And a server that fetches each repository's runtime is connected
    When I run `weft deploy shop`
    And the server takes its next job
    Then the server built it and reported back
    And `weft deployments list shop` says "runs on Node 22.11.0 with npm and Bun 1.3.4"
    And the router on that server answers "shop.weft.test/api/runtime" with "Bun at /api/runtime"
    And the router on that server answers "shop.weft.test/api/node" with "Node at /api/node"
    And the router on that server answers "shop.weft.test/blog" with "Rendered by the function at /blog"

  Scenario: An output whose every function asks for Bun runs them all on Bun
    Given Node 20.18.1, 22.11.0 (LTS) and 23.3.0 are published
    And Bun 1.3.4 is published, and is Bun's latest
    And the repository acme/shop is a SvelteKit app built with its Vercel adapter, its every function given to Bun
    And a server that fetches each repository's runtime is connected
    When I run `weft deploy shop`
    And the server takes its next job
    Then the server built it and reported back
    And `weft deployments list shop` says "runs on Node 22.11.0 with npm and Bun 1.3.4"
    And the router on that server answers "shop.weft.test/api/runtime" with "Bun at /api/runtime"
    And the router on that server answers "shop.weft.test/blog" with "Rendered by the function at /blog"
