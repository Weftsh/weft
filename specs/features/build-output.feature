Feature: Apps built for Vercel's Build Output API
  A framework's Vercel adapter (SvelteKit's, Astro's, Nuxt's) builds into `.vercel/output`: static files,
  Node functions, and the routes between them. Weft serves that output as it is, on the server that built
  it, and runs the functions there. What it holds that Weft does not run yet is named on the deploy.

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

  Scenario: An edge function is named on the deploy, and the rest still deploys
    Given the repository acme/shop is a SvelteKit app built with its Vercel adapter, with an edge function at "api/geo"
    And a server is connected
    When I run `weft deploy shop`
    And the server takes its next job
    Then the server built it and reported back
    And `weft deployments list shop` says ".vercel/output/config.json: functions/api/geo.func: an edge function: not run yet"
    And the router on that server answers "shop.weft.test/blog" with "Rendered by the function at /blog"
