@browser
Feature: The dashboard: marketplace catalog while Neon is Coming soon
  A member browses the curated marketplace catalog. Everything in it is Coming soon until a server can run it, so the page
  has no provision form and says that nothing can be provisioned yet (decision 0214).

  Background:
    Given octocat is a member of the team

  Scenario: A member browses the marketplace catalog
    When I open the marketplace signed in as "octocat"
    Then I see "Self-Hosted Neon"
    And I see "Coming soon"
    And the marketplace page fits desktop and phone widths
    And axe finds nothing wrong at desktop and phone widths
    And nothing scrolls sideways on a phone

  Scenario: The list of projects leads to the marketplace
    When I open the dashboard signed in as "octocat"
    Then the list of projects leads to the marketplace
