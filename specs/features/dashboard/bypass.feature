@browser
Feature: The dashboard: a project's bypass tokens
  CI, Playwright and agents open a project's protected previews with a bypass token in a header, as Vercel's
  protection bypass does. From the project's Access tab a member makes one, as `weft bypass create` does, sees it
  once and never again, and revokes one after typing its id.

  Background:
    Given octocat is a member of the team

  Scenario: A new token is shown once, and the list keeps only its id and scope
    Given the team has a project "ci" from "acme/ci"
    When I open the access of "ci" signed in as "octocat"
    And I make a bypass token that opens production too
    Then I see "shown this once: keep it in your CI's secrets"
    And the page shows the token the API made, once
    And the list has that token's id, for "Previews and production"
    When I reload the page
    Then the page does not show that token

  Scenario: Revoking a token asks for its id to be typed, and then the API has it no more
    Given the team has a project "ci-revoke" with a bypass token
    When I open the access of "ci-revoke" signed in as "octocat"
    And I start revoking that token
    Then revoking stays shut until that token's id is typed
    When I type that token's id and revoke it
    Then I see "ci-revoke has no bypass tokens"
    And the API lists no bypass tokens on "ci-revoke"

  Scenario: A token revoked just after it was made is no longer shown, as if it still opened anything
    Given the team has a project "ci-gone" from "acme/ci"
    When I open the access of "ci-gone" signed in as "octocat"
    And I make a bypass token that opens production too
    Then the page shows the token the API made, once
    When I start revoking that token
    And I type that token's id and revoke it
    Then I see "ci-gone has no bypass tokens"
    And the page no longer shows the token itself
