@browser
Feature: The dashboard: marketplace Self-Hosted Neon and BYO-S3 backup
  A member browses the curated marketplace catalog, provisions Self-Hosted Neon, links it to a project so
  DATABASE_URL is wired automatically, configures BYO-S3 backup credentials, and starts a backup, as
  `weft marketplace` does (decision 0214). Coming Soon templates stay listed and cannot be provisioned.

  Background:
    Given octocat is a member of the team

  Scenario: A member provisions Self-Hosted Neon and links a project
    Given the team has a project "mkt-shop" from "acme/shop"
    When I open the marketplace signed in as "octocat"
    Then I see "Self-Hosted Neon"
    And I see "Coming soon"
    When I provision Self-Hosted Neon as "shop-db"
    Then the marketplace service "shop-db" is on the page
    When I link "mkt-shop" to "shop-db"
    Then the marketplace service "shop-db" says "mkt-shop"
    And the API says "shop-db" is linked to "mkt-shop"
    And the marketplace page fits desktop and phone widths
    And axe finds nothing wrong at desktop and phone widths
    And nothing scrolls sideways on a phone

  Scenario: The list of projects leads to the marketplace
    When I open the dashboard signed in as "octocat"
    Then the list of projects leads to the marketplace
