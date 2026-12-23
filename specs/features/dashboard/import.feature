@browser
Feature: The dashboard: importing a project from Vercel
  A team moving from Vercel brings a project over from the Projects page, as `weft import vercel` does: its
  repository, root directory, the build settings made on Vercel's dashboard (decision 0098), variables for production
  and previews, and custom domains, read with a Vercel token
  that is used for that import and never kept. Whatever cannot carry over is named, with what to do instead, and the
  import ends with the switch from Vercel, step by step: deploy production first, then each domain's record, said
  against where DNS points it now (decision 0098). The
  browser tests' control plane reaches a stand-in for Vercel's API (tools/e2e/vercel.mjs), which has `storefront`,
  linked to acme/shop, and `loose`, linked to no repository.

  Background:
    Given octocat is a member of the team

  Scenario: A member imports a Vercel project, and the API has its repository, variables and domains
    When I open the dashboard
    And I sign in with GitHub as "octocat"
    And I import "storefront" from Vercel
    Then I see "Imported storefront from Vercel as a new project, storefront."
    And I see the project "storefront"
    And the API has "storefront" from "acme/shop" with the variable "GREETING" and the domain "www.storefront.example"
    And I see "Carried the build settings made on Vercel's dashboard: build command npm run build --if-present."
    And the API says "storefront" builds with the command "npm run build --if-present"
    And the switch from Vercel says "Deploy production first, so it answers once DNS points here: weft deploy storefront"
    And the switch from Vercel says "www.storefront.example"
    And the import names "API_SECRET" among what it did not carry over
    And the page does not show the Vercel token
    And the Vercel token field is marked secret for a browser agent

  Scenario: Importing into a project the team has adds to it
    Given the team has a project "shop" from "acme/shop"
    When I open the dashboard
    And I sign in with GitHub as "octocat"
    And I import "storefront" from Vercel into "shop"
    Then I see "Imported storefront from Vercel into shop, which the team had."
    And the API has the variable "GREETING" on "shop"

  Scenario: A token Vercel refuses is refused, in Vercel's words
    When I open the dashboard
    And I sign in with GitHub as "octocat"
    And I import "storefront" from Vercel into "refused" with a token Vercel refuses
    Then I see "Vercel did not accept the token for this project or team"
    And the API does not list the project "refused"

  Scenario: A Vercel project linked to no repository is refused, and says what to do
    When I open the dashboard
    And I sign in with GitHub as "octocat"
    And I import "loose" from Vercel
    Then I see "loose is not linked to a GitHub repository on Vercel"
    And I see "then import into it by its name"
    And the refusal shows "weft projects create" as code, as the API wrote it between backticks
    And the API does not list the project "loose"

  Scenario: The projects page after an import reads well for everyone, on a desktop and on a phone
    When I open the dashboard
    And I sign in with GitHub as "octocat"
    And I import "storefront" from Vercel into "store-two"
    Then axe finds nothing wrong at desktop and phone widths
    And nothing scrolls sideways on a phone

  Scenario: A variable with a long name that was not carried over is read whole
    When I open the dashboard
    And I sign in with GitHub as "octocat"
    And I import "long-names" from Vercel into "long-variable"
    Then all of "NEXT_PUBLIC_THE_ADDRESS_OF_THE_STAGING_PAYMENT_GATEWAY_FOR_LOCAL_WORK" can be read at desktop and phone widths
    And nothing scrolls sideways on a phone
