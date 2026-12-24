Feature: Builds on your servers
  A connected server's agent claims each deploy's build, runs the commands the repository asks for, and
  reports back. A ready build of main goes live; a failed one says why and leaves production alone.

  Background:
    Given the control plane is running
    And I ran `weft projects create shop --repo acme/shop`

  Scenario: A deploy is built on a connected server and goes live
    Given the repository acme/shop builds with "mkdir -p dist && echo hello > dist/index.html"
    And a server is connected
    When I run `weft deploy shop`
    And the server takes its next job
    Then the server built it and reported back
    And the build on the server has "dist/index.html"
    And production serves the latest deployment

  Scenario: A ready build is served at its production URL, and its preview needs sign-in
    Given the repository acme/shop builds with "mkdir -p dist && echo '<h1>Hello from Weft</h1>' > dist/index.html" into "dist"
    And a server is connected
    When I run `weft deploy shop`
    And the server takes its next job
    Then the router on that server answers "shop.weft.test/" with "<h1>Hello from Weft</h1>"
    And the router on that server asks for sign-in at "main--shop.preview.test/"

  Scenario: A project with a root directory is built and served from it
    Given I ran `weft projects create site --repo acme/monorepo --root-directory web/site`
    And the repository acme/monorepo has a site in "web/site" that builds "<h1>The site, from its own directory</h1>" into "dist"
    And a server is connected
    When I run `weft deploy site`
    And the server takes its next job
    Then the server built it and reported back
    And the router on that server answers "site.weft.test/" with "<h1>The site, from its own directory</h1>"

  Scenario: A build command runs a program its dependencies installed, as on Vercel
    Given I ran `weft projects create site --repo acme/monorepo --root-directory web/site`
    And the repository acme/monorepo has a site in "web/site" whose build runs "greet", which its workspace's install puts in node_modules/.bin
    And a server is connected
    When I run `weft deploy site`
    And the server takes its next job
    Then the server built it and reported back
    And the router on that server answers "site.weft.test/" with "hello from a dependency"

  Scenario: A failing build says why and production stays as it was
    Given the repository acme/shop builds with "echo 'Error: DATABASE_URL is not set' >&2; exit 1"
    And a server is connected
    When I run `weft deploy shop`
    And the server takes its next job
    Then the server reported "Error: DATABASE_URL is not set"
    And `weft deployments list shop` shows the latest deployment as "failed"
    And `weft deployments list shop` says "Error: DATABASE_URL is not set"
    And nothing is in production

  Scenario: What a deploy asks for and Weft does not do is listed on the deployment
    Given the repository acme/shop has this vercel.json:
      """
      { "buildCommand": "true", "regions": ["iad1"] }
      """
    And a server is connected
    When I run `weft deploy shop`
    And the server takes its next job
    Then the server built it and reported back
    And `weft deployments list shop` says "vercel.json: regions: ignored: autoscaling decides placement"

  Scenario: A server waiting for work starts a deploy the moment it is asked for
    Given the repository acme/shop builds with "mkdir -p dist && echo hello > dist/index.html" into "dist"
    And a server is connected and waiting for work
    When I run `weft deploy shop`
    Then the server is given the deploy in the claim it was waiting in
    And the router comes to serve "hello" at "shop.weft.test/"

  Scenario: With nothing to build, a server waits
    Given a server is connected
    When the server takes its next job
    Then it had nothing to do
