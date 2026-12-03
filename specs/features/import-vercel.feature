Feature: Moving from Vercel
  `weft import vercel` takes a Vercel token and copies a Vercel project to Weft: its repository and root
  directory, its variables for production and previews, and its custom domains (decision 0015). What cannot
  carry over is named, with what to do instead. The token is used once and never kept.

  Background:
    Given the control plane is running
    And Vercel has a project "storefront" for the token "vercel-token", linked to acme/storefront in "apps/web"
    And the Vercel project has these variables:
      | name         | value                         | targets             |
      | DATABASE_URL | postgres://db.internal/shop   | production          |
      | API_URL      | https://staging.example.com   | preview,development |
      | STRIPE_KEY   |                               | production,preview  |
    And the Vercel project has the domains "storefront.com, www.storefront.com, storefront.vercel.app"

  Scenario: A Vercel project moves with its variables and domains
    When I run `weft import vercel storefront` with the Vercel token "vercel-token"
    Then the command succeeds
    And it prints "Imported storefront from Vercel"
    And `weft projects get storefront` shows "root    apps/web"
    And `weft env pull storefront --environment production` prints "DATABASE_URL=postgres://db.internal/shop"
    And `weft env pull storefront --environment preview` prints "API_URL=https://staging.example.com"
    And `weft domains list storefront` shows "www.storefront.com"

  Scenario: What cannot carry over is named, with what to do instead
    When I run `weft import vercel storefront` with the Vercel token "vercel-token"
    Then it prints "STRIPE_KEY: Vercel keeps it sensitive"
    And it prints "storefront.vercel.app"
    And `weft domains list storefront` does not show "vercel.app"

  Scenario: Build settings made on Vercel's dashboard are named, since vercel.json is what Weft reads
    Given the Vercel project's dashboard sets its build command to "pnpm build:web"
    When I run `weft import vercel storefront` with the Vercel token "vercel-token"
    Then it prints "Vercel's dashboard sets buildCommand to `pnpm build:web`"

  Scenario: A token Vercel refuses imports nothing
    When I run `weft import vercel storefront` with the Vercel token "not-the-token"
    Then the command fails with exit code 4
    And `weft projects list` shows "No projects yet"
