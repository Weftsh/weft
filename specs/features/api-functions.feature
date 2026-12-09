Feature: Functions in api/
  A project made for Vercel keeps its server code as functions in `api/`, one file each, and deploys with no
  configuration: each Node file there answers at its own path, `api/users/[id].js` at `/api/users/42`, called as
  Vercel calls it, with Vercel's helpers on the request and response, and the site's own files beside them. The
  functions' source is never served (decision 0135). Beside a server made for Vercel (an Express or Hono app), or the
  Node server of Next.js, Nuxt, Nitro, SvelteKit or Astro, they answer their paths in the server's own process and the
  server every other, Next.js the rest of `/api` too (decisions 0136, 0137). Functions that ask for Bun (`bunVersion`,
  or `engines.bun`) run on Bun, fetched beside the package manager, as Vercel runs them (decision 0159). Two functions
  that would answer the same path fail the deploy, in Vercel's words; a function in a language Weft does not run is
  named on the deploy.

  Background:
    Given the control plane is running
    And I ran `weft projects create shop --repo acme/shop`

  Scenario: Each function answers at its own path, beside the site's files, and its source is never served
    Given the repository acme/shop is a site with Node functions in api/
    And a server is connected
    When I run `weft deploy shop`
    And the server takes its next job
    Then the server built it and reported back
    And the router on that server answers "shop.weft.test/" with "The shop"
    And the router on that server answers "shop.weft.test/api/hello?name=Ada" with "Hello, Ada"
    And the router on that server answers "shop.weft.test/api/users/42?tab=orders" with '{"id":"42","tab":"orders"}'
    And the router on that server answers "shop.weft.test/api/time" with "GET /api/time"
    And the router on that server answers "shop.weft.test/api/edge" with "Edge at /api/edge"
    And the router on that server answers "shop.weft.test/api/own-server" with "From its own server"
    And the router on that server answers "shop.weft.test/api/hello.js?name=Bo" with "Hello, Bo"
    And the router on that server answers "shop.weft.test/api/_greet.js" with status 404
    And the router on that server answers "shop.weft.test/api/nothing" with status 404

  Scenario: A function reads a JSON body as Vercel's helpers read it, and one that is not JSON is answered 400
    Given the repository acme/shop is a site with Node functions in api/
    And a server is connected
    When I run `weft deploy shop`
    And the server takes its next job
    Then the server built it and reported back
    And a POST of {"items":2} as JSON to "shop.weft.test/api/echo" is answered 200 with "{"got":{"items":2}}"
    And a POST of {"items": as JSON to "shop.weft.test/api/echo" is answered 400 with ""

  Scenario: Two functions that would answer the same path fail the deploy, as on Vercel
    Given the repository acme/shop has the functions "api/user.js" and "api/user.ts"
    And a server is connected
    When I run `weft deploy shop`
    And the server takes its next job
    Then the server's build failed
    And `weft deployments list shop` says 'The path "api/user.js" has conflicts with "api/user.ts"'

  Scenario: A function in a language Weft does not run is named on the deploy, and the Node ones run
    Given the repository acme/shop has the functions "api/hello.js" and "api/report.py"
    And a server is connected
    When I run `weft deploy shop`
    And the server takes its next job
    Then the server built it and reported back
    And `weft deployments list shop` says "api/report.py: (whole file): a Python function, which Weft does not run"
    And the router on that server answers "shop.weft.test/api/hello" with "Hello, stranger"
    And the router on that server answers "shop.weft.test/api/report" with status 404

  Scenario Outline: Beside a server made for Vercel, each function answers its path and the server every other
    Given the repository acme/shop, made for Vercel, runs <framework> from <entry>, which <shape>
    And it has Node functions in api/ beside it
    And a server is connected
    When I run `weft deploy shop`
    And the server takes its next job
    Then the server built it and reported back
    And `weft deployments list shop` says "the function api/users/[id]"
    And the router on that server answers "shop.weft.test/hi" with "Hello from <framework> at /hi"
    And the router on that server answers "shop.weft.test/logo.txt" with "a file from public"
    And the router on that server answers "shop.weft.test/api/hello?name=Ada" with "Hello, Ada"
    And the router on that server answers "shop.weft.test/api/hello.js" with "Hello, stranger"
    And the router on that server answers "shop.weft.test/api/users/42" with '{"id":"42"}'
    And the router on that server answers "shop.weft.test/api/nothing" with status 404
    And the router on that server answers "shop.weft.test/package.json" with status 404 and "no route"

    Examples:
      | framework | entry         | shape                           |
      | Express   | index.js      | exports its app                 |
      | Hono      | src/index.mjs | exports an app with a fetch     |
      | Express   | server.js     | listens on port 3000 of its own |

  Scenario: Beside Next.js, each function answers its path, and Next.js every other, its own API routes too
    Given the repository acme/shop is a Next.js app with no deploy config
    And it has Node functions in api/ beside it
    And a server is connected
    When I run `weft deploy shop`
    And the server takes its next job
    Then the server built it and reported back
    And the router on that server answers "shop.weft.test/api/hello?name=Ada" with "Hello, Ada"
    And the router on that server answers "shop.weft.test/api/users/42" with '{"id":"42"}'
    And the router on that server answers "shop.weft.test/api/auth/session" with "Next.js build b1 at /api/auth/session"
    And the router on that server answers "shop.weft.test/pricing" with "Next.js build b1 at /pricing"

  Scenario: Beside a Nitro server, each function answers its path and the server every other but the rest of /api
    Given the repository acme/shop is a Nitro app with no deploy config
    And it has Node functions in api/ beside it
    And a server is connected
    When I run `weft deploy shop`
    And the server takes its next job
    Then the server built it and reported back
    And the router on that server answers "shop.weft.test/api/hello?name=Ada" with "Hello, Ada"
    And the router on that server answers "shop.weft.test/api/users/42" with '{"id":"42"}'
    And the router on that server answers "shop.weft.test/api/nothing" with status 404
    And the router on that server answers "shop.weft.test/pricing" with "Nitro at /pricing"

  Scenario: Functions that ask for Bun run on Bun, fetched beside the package manager, as on Vercel
    Given Node 20.18.1, 22.11.0 (LTS) and 23.3.0 are published
    And Bun 1.3.4 is published, and is Bun's latest
    And the repository acme/shop is a site whose functions in api/ say what runs them, and its vercel.json says
      """
      { "bunVersion": "1.x" }
      """
    And a server that fetches each repository's runtime is connected
    When I run `weft deploy shop`
    And the server takes its next job
    Then the server built it and reported back
    And `weft deployments list shop` says "runs on Node 22.11.0 with npm and Bun 1.3.4"
    And the router on that server answers "shop.weft.test/api/runtime" with "Bun"
    And the router on that server answers "shop.weft.test/api/users/42" with '{"id":"42","on":"Bun"}'
    And the router on that server answers "shop.weft.test/" with "The shop"
