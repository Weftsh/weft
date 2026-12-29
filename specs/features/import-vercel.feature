Feature: Moving from Vercel
  `weft import vercel` takes a Vercel token and copies a Vercel project to Weft: its repository and root
  directory, its variables for production and previews, and its custom domains (decision 0015). What cannot
  carry over is named, with what to do instead. The token is used once and never kept. Build settings made on
  Vercel's dashboard become the project's own, and the import ends by walking each domain's switch to Weft
  (decision 0098).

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
    And storefront keeps its id on Vercel, "prj_storefront", which a vercel.json names it by among related projects

  Scenario: What cannot carry over is named, with what to do instead
    When I run `weft import vercel storefront` with the Vercel token "vercel-token"
    Then it prints "STRIPE_KEY: Vercel keeps it sensitive"
    And it prints "storefront.vercel.app"
    And `weft domains list storefront` does not show "vercel.app"

  Scenario: Build settings made on Vercel's dashboard become the project's own
    Given the Vercel project's dashboard sets its build command to "pnpm build:web"
    And the Vercel project's dashboard sets its output directory to "out"
    When I run `weft import vercel storefront` with the Vercel token "vercel-token"
    Then it prints "Carried the build settings made on Vercel's dashboard: build command `pnpm build:web`, output directory `out`"
    And `weft projects get storefront` shows "build   pnpm build:web"
    And `weft projects get storefront` shows "output  out"

  Scenario: A build setting Weft cannot take is named, and the rest are carried
    Given the Vercel project's dashboard sets its build command to "pnpm build:web"
    And the Vercel project's dashboard sets its output directory to "../dist"
    And the Vercel project's dashboard sets its framework to "nextjs"
    When I run `weft import vercel storefront` with the Vercel token "vercel-token"
    Then it prints "Carried the build settings made on Vercel's dashboard: build command `pnpm build:web`."
    And it prints "Vercel's dashboard sets outputDirectory to `../dist`, which Weft cannot take"
    And it prints "Vercel's dashboard sets framework to `nextjs`, and Weft reads it from vercel.json"

  Scenario: The import walks each domain's switch from Vercel to Weft
    Given the control plane answers DNS for its domains
    And DNS points "www.storefront.com" at "cname.vercel-dns.com"
    When I run `weft import vercel storefront` with the Vercel token "vercel-token"
    Then it prints "1. Deploy production first, so it answers once DNS points here: weft deploy storefront"
    And it prints "www.storefront.com points at Vercel (cname.vercel-dns.com): make it CNAME www storefront.weft.test"
    And it prints "Weft takes each domain's certificate as soon as its record resolves."
    And it prints "`weft domains list storefront` says when each is live."
    And it does not print "Deploy it with"

  Scenario: What it says to do for a folder's deploy names the folder, not the repository
    Given a server is connected
    And I ran `weft projects create storefront --repo acme/storefront`
    And a folder holding an app whose message.txt says "from my laptop"
    When I run `weft deploy storefront --folder .` in the folder
    And the server takes its next job
    And I run `weft import vercel storefront` with the Vercel token "vercel-token"
    Then it prints "Deploy again, so production has the variables imported: `weft deploy storefront --folder <folder>`"
    When I run `weft deploy storefront --folder .` in the folder
    And the server takes its next job
    Then the router on that server answers "storefront.weft.test/" with "from my laptop"

  Scenario: A token Vercel refuses imports nothing
    When I run `weft import vercel storefront` with the Vercel token "not-the-token"
    Then the command fails with exit code 4
    And `weft projects list` shows "No projects yet"
