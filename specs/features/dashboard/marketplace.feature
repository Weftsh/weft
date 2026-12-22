@browser
Feature: The dashboard: marketplace catalog while Neon is Coming soon
  A member browses the curated marketplace catalog. Self-Hosted Neon is Coming soon until Phase 2;
  Phase 1 ships the marketplace page, catalog, contracts, and a first-class Neon detail with an honest
  interactive restore preview (no live WAL or provisioned database yet).

  Background:
    Given octocat is a member of the team

  Scenario: A member browses the marketplace catalog
    When I open the marketplace signed in as "octocat"
    Then I see "Self-Hosted Neon"
    And I see "Coming soon"
    And I see "Compute on your server. History in your bucket."
    And I see "Point-in-time restore"
    And I see "Interactive preview"
    And I see "DATABASE_URL"
    And the marketplace page fits desktop and phone widths
    And axe finds nothing wrong at desktop and phone widths
    And nothing scrolls sideways on a phone

  Scenario: The main nav and the list of projects lead to the marketplace
    When I open the dashboard signed in as "octocat"
    Then the main nav leads to the marketplace
    And the list of projects leads to the marketplace

  Scenario: The Self-Hosted Neon timeline preview stays honest
    When I open the marketplace signed in as "octocat"
    And I scrub the Neon restore timeline to hour 12
    Then I see "Selected: now − 12h"
    And the Neon clone action is disabled
    And I see "Preview only — connect a live Self-Hosted Neon database to clone branches."
