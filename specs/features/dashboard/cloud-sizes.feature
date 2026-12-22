@browser
Feature: The dashboard: the size of the servers Weft makes in a cloud account
  A team picks the size of the servers Weft makes in its cloud account, from those the provider offers in the
  account's region, each with its vCPUs, memory, disk and monthly price. The size stays out of the way until asked
  for: left alone, under "Advanced", Weft makes servers of the size it picks (2 vCPUs and about 4 GB: cx22 on
  Hetzner). A connected account shows its size, and a member changes it there, for the servers made after. The
  browser tests' control plane reaches a stand-in for Hetzner's API (tools/e2e/cloud.mjs).

  Background:
    Given octocat is a member of the team
    And the team has no cloud accounts

  Scenario: The connect form keeps the size Weft picks, and offers the provider's sizes under Advanced
    When I open the servers signed in as "octocat"
    And I choose "Hetzner" to connect
    Then Advanced says "Weft runs at most 3 servers there, each of cx22"
    When I fill in the region "fsn1" and an API token, and open Advanced
    Then the server size choice offers "cx22 · €4.51 a month · 2 vCPUs · 4 GB · 40 GB disk (default)"
    And the server size choice offers "cx32 · €8.99 a month · 4 vCPUs · 8 GB · 80 GB disk"
    And the server size choice does not offer "cax11"
    And the server size chosen is "cx22"
    When I choose the server size "cx32"
    Then Advanced says "Weft runs at most 3 servers there, each of cx32"
    And axe finds nothing wrong at desktop and phone widths
    And nothing scrolls sideways on a phone
    When I connect the account
    Then the "Connect a cloud account" form closes, saying "Connected hetzner in fsn1"
    And the API says hetzner makes servers of "cx32"
    And hetzner's account says "cx32"

  Scenario: Connecting without opening Advanced makes servers of the size Weft picks
    When I open the servers signed in as "octocat"
    And I connect Hetzner in "fsn1" with up to 2 servers
    Then the API says hetzner makes servers of "cx22"
    And hetzner's account says "cx22"

  Scenario: A member changes a connected account's server size, for the servers made after
    Given the team has a Hetzner account in "nbg1"
    When I open the servers signed in as "octocat"
    And I make a server in hetzner
    And I open changing the server size in hetzner
    Then the server size choice in hetzner's account offers "cx42 · €17.49 a month · 8 vCPUs · 16 GB · 160 GB disk"
    And axe finds nothing wrong at desktop and phone widths
    And nothing scrolls sideways on a phone
    When I choose "cx42" as the server size in hetzner and save it
    Then I see "hetzner now makes servers of cx42 from now on, €17.49 a month each; those already made keep their size."
    And the API says hetzner makes servers of "cx42"
    And hetzner's account says "cx42"
    And hetzner's account says "1 of at most 2 servers running · up to €22.00 a month"
    When I reload the servers
    Then hetzner's account says "cx42"
