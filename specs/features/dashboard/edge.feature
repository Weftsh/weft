@browser
Feature: The dashboard: a team's edge address
  Under its cloud accounts, the Servers page says where every app answers: at its own server's address, or, with
  edge mode on, at one address on two of the team's servers in a cloud account, which survives either of them
  (decision 0086). A member turns it on in an account in one click, as `weft edge enable` does, and is told in the
  API's words why when it cannot be. Turning it on for real needs two servers that call in, and its address is
  given back two minutes after it is turned off, so that and turning it off are run by hand (docs/e2e.md, flow 74).

  Background:
    Given octocat is a member of the team
    And the team has no cloud accounts

  Scenario: With a cloud account, the page says where every app answers, and offers edge mode there
    Given the team has a Hetzner account in "nbg1"
    When I open the servers signed in as "octocat"
    Then the edge address says "Each app answers at its own server's address. Edge mode gives every app one address, on two of your servers in a cloud account, that survives either."
    And the edge address offers "Turn on in Hetzner"

  Scenario: Edge mode is not turned on without two servers that can hold its address, and the page says why
    Given the team has a Hetzner account in "nbg1" with a server in it
    When I open the servers signed in as "octocat"
    And I click "Turn on in Hetzner" in the edge address
    Then the edge address says "edge mode needs two of your servers in hetzner that are online and take production: 0 are"
    And the API says the team has no edge
