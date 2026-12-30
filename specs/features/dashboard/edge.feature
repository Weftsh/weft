@browser
Feature: The dashboard: a team's edge address
  Under its cloud accounts, the Servers page says where every app answers: at its own server's address, or, with
  edge mode on, at one permanent address starting with one online production server and automatically adding a
  failover standby when a second server joins (decision 0086). A member turns it on in an account in one click, as
  `weft edge enable` does, and is told in the API's words why when it cannot be.

  Background:
    Given octocat is a member of the team
    And the team has no cloud accounts

  Scenario: With a cloud account, the page says where every app answers, and offers edge mode there
    Given the team has a Hetzner account in "nbg1"
    When I open the servers signed in as "octocat"
    Then the edge address says "Each app answers at its own server's address. Edge mode gives every app one permanent address, starting with one online production server and automatically adding failover standby when a second joins."
    And the edge address offers "Turn on in Hetzner"

  Scenario: Edge mode is not turned on without an online production server, and the page says why
    Given the team has a Hetzner account in "nbg1" with a server in it
    When I open the servers signed in as "octocat"
    And I click "Turn on in Hetzner" in the edge address
    Then the edge address says "edge mode needs at least one of your servers in hetzner that is online and takes production: none are"
    And the API says the team has no edge

  Scenario: Single-server edge mode clearly shows no standby yet and reads cleanly on desktop and phone
    Given the team has a Hetzner account in "nbg1"
    And the edge endpoint reports single-server edge "95.217.0.50" held by "srv_1"
    When I open the servers signed in as "octocat"
    Then the edge address shows the badge "Single-server (no standby)"
    And the edge address says "Every app answers at 95.217.0.50, held by srv_1 in single-server mode (no standby yet — automatic failover activates when a second online production server is added)."
    And the edge address offers "Turn off 95.217.0.50"
    And nothing scrolls sideways on a phone

  Scenario: HA edge mode clearly shows the standby server and reads cleanly on desktop and phone
    Given the team has a Hetzner account in "nbg1"
    And the edge endpoint reports HA edge "95.217.0.50" held by "srv_1" with standby "srv_2"
    When I open the servers signed in as "octocat"
    Then the edge address shows the badge "HA standby active"
    And the edge address says "Every app answers at 95.217.0.50, held by srv_1, with srv_2 standing by for automatic failover."
    And the edge address offers "Turn off 95.217.0.50"
    And nothing scrolls sideways on a phone

  Scenario: Turning edge mode off says each custom domain to change by hand on a line of its own
    Given the team has a Hetzner account in "nbg1"
    And the edge endpoint reports single-server edge "95.217.0.50" held by "srv_1"
    And turning it off leaves "shop.example" and "new.example" to point at "203.0.113.1"
    When I open the servers signed in as "octocat"
    And I click "Turn off 95.217.0.50" in the edge address
    And I type "95.217.0.50" and turn it off
    Then the page says these, each on a line of its own, at desktop and phone widths:
      | hetzner gives 95.217.0.50 to another customer then. If it is the A record of a custom domain, change that now. |
      | Point shop.example at 203.0.113.1. |
      | Point new.example at 203.0.113.1. |
    And nothing scrolls sideways on a phone
