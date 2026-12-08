Feature: Functions in api/
  A project made for Vercel keeps its server code as functions in `api/`, one file each, and deploys with no
  configuration: each Node file there answers at its own path, `api/users/[id].js` at `/api/users/42`, called as
  Vercel calls it, with Vercel's helpers on the request and response, and the site's own files beside them. The
  functions' source is never served (decision 0135). Two functions that would answer the same path fail the deploy, in
  Vercel's words; a function in a language Weft does not run is named on the deploy.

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
