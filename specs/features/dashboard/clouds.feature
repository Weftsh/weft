@browser
Feature: The dashboard: a team's cloud accounts
  A team that would rather Weft made its servers connects its own DigitalOcean, Hetzner or Vultr account, with a
  limit on how many Weft may run there, as `weft clouds connect` does. On the Servers page a member connects one,
  sees the most its limit costs a month, raises the limit in one click near it (decision 0073), sets how the
  autoscaler treats it (on, a dry run that only says what it would do, or off), makes a server in it, destroys one
  after typing its id, and disconnects it once Weft runs nothing there. The form says what token to make for the
  provider chosen, and the control plane checks the token and the region with the provider before it connects
  anything (decision 0171), and that the token sees the servers Weft made there before. The browser tests' control
  plane reaches a stand-in for Hetzner's API (tools/e2e/cloud.mjs).

  Background:
    Given octocat is a member of the team
    And the team has no cloud accounts

  Scenario: A member connects a Hetzner account, and the API has it, never its token
    When I open the servers signed in as "octocat"
    And I connect Hetzner in "fsn1" with up to 2 servers
    Then the "Connect a cloud account" form closes, saying "Connected hetzner in fsn1: Weft may run up to 2 servers there, about €9.02 a month at most: €4.51 each."
    And the API lists hetzner in "fsn1" with up to 2 servers
    And the page does not show the cloud's token
    And the token field is marked secret for a browser agent

  Scenario: A token the provider refuses is refused, in the provider's words, saying what token to make
    When I open the servers signed in as "octocat"
    And I connect Hetzner in "fsn1" with a token the provider refuses
    Then the cloud form refuses, saying "hetzner refused the token: unable to authenticate. A Read & Write token of a project kept for Weft's servers alone"
    And the API lists no cloud accounts

  Scenario: A token of another account is refused while Weft has a server in the first, and a person may leave it
    Given the team has a Hetzner account in "nbg1" with a server in it
    When I open the servers signed in as "octocat"
    And I connect Hetzner in "fsn1" with up to 1 servers
    Then the cloud form refuses a token that does not see the server
    And the API lists hetzner in "nbg1" with up to 2 servers
    When I connect it all the same, leaving those servers
    Then I see "Connected hetzner in fsn1"
    And the API lists hetzner in "fsn1" with up to 1 servers

  Scenario: While a server's machine may still be made, a token of another account waits, and nobody is offered to leave it
    Given the team has a Hetzner account in "nbg1" that has not said whether it made a server
    When I open the servers signed in as "octocat"
    And I connect Hetzner in "fsn1" with up to 2 servers
    Then the cloud form says to try again once Hetzner has said whether it made the server
    And it does not offer to connect all the same
    And the API lists hetzner in "nbg1" with up to 2 servers

  Scenario: The form says what token to make for the provider chosen, as narrow as it allows (decision 0171)
    When I open the servers signed in as "octocat"
    And I choose "Hetzner" to connect
    Then the token field says "A Read & Write token of a project kept for Weft's servers alone"
    And the region field suggests "fsn1"
    When I choose "DigitalOcean" to connect
    Then the token field says "A personal access token with custom scopes: droplet:create, droplet:read, droplet:delete"
    And the region field suggests "fra1"

  Scenario: An account says the most it costs a month, and near its limit is raised in one click
    Given the team has a Hetzner account in "nbg1" with a server in it
    When I open the servers signed in as "octocat"
    Then hetzner's account says "1 of at most 2 servers running · up to €9.02 a month"
    And hetzner's account says "Near its limit: one more server and Weft adds no more."
    When I click "Raise to 4 · up to €18.04 a month" in hetzner's account
    Then I see "hetzner may now run up to 4 servers, about €18.04 a month at most: €4.51 each."
    And hetzner's account says "1 of at most 4 servers running · up to €18.04 a month"
    And the API lists hetzner in "nbg1" with up to 4 servers

  Scenario: An account at its limit says why its apps stay where they are, and what would help
    Given the team has a Hetzner account in "nbg1" with a server in it
    And the API says that hetzner is at its limit, and why its apps stay:
      """
      srv_3 has 88% of its memory free, and nothing can move there.
      shop's production stays on srv_1, because shop.a-rather-long-name-for-a-shop-that-sells-everything.example points at that server's address. `weft servers drain srv_1` moves it, and says which record to change.
      srv_3 takes only previews. `weft servers label srv_3 prod,preview` lets production go there too.
      """
    When I open the servers signed in as "octocat"
    Then hetzner's account says "At its limit: Weft adds no servers."
    And under it is each of those sentences, on a line of its own, with its commands as code
    And the button that raises the limit is at their right at 1280 pixels, and below them at 375
    And axe finds nothing wrong at desktop and phone widths
    And nothing scrolls sideways on a phone

  Scenario: A member sets the autoscaler to a dry run
    Given the team has a Hetzner account in "nbg1"
    When I open the servers signed in as "octocat"
    And I set autoscaling in hetzner to "Dry run"
    Then I see "Autoscaling in hetzner is a dry run"
    And the API says autoscaling in hetzner is "dry-run"

  Scenario: A choice for the autoscaler that is refused goes back to how it is
    Given the team has a Hetzner account in "nbg1"
    When I open the servers signed in as "octocat"
    And I set autoscaling in hetzner to "Dry run", which the API refuses with "The database is away"
    Then I see "The database is away"
    And autoscaling in hetzner shows "Off"
    And the API says autoscaling in hetzner is "off"

  Scenario: A member makes a server in the account, and destroys it after typing its id
    Given the team has a Hetzner account in "nbg1"
    When I open the servers signed in as "octocat"
    And I make a server in hetzner
    Then I see "It installs Weft as it first boots"
    And the new server is listed as "provisioning", made in hetzner
    When I start destroying the new server
    Then destroying does not call the API yet
    And the destroy dialog names the impact on apps, the cloud VM and billing
    And destroying stays shut until the new server's id is typed
    When I type the new server's id and destroy it
    Then I see that the new server was destroyed in hetzner
    And the API lists no servers in hetzner

  Scenario: While a server is being made, its button is named by the words it shows
    Given the team has a Hetzner account in "nbg1"
    When I open the servers signed in as "octocat"
    And I press "Make a server" in hetzner's account, and Weft takes its time
    Then the button says "Making…" while Weft works
    And axe finds nothing wrong at desktop and phone widths
    And the name of the button that says "Making…" holds "hetzner" too
    When Weft answers
    Then I see "It installs Weft as it first boots"

  Scenario: Destroy is a danger action, apart from Diagnose, with no sideways scroll on a phone
    Given the team has a Hetzner account in "nbg1" with a server in it
    When I open the servers signed in as "octocat"
    Then Destroy is a danger action, apart from Diagnose, at desktop and phone widths
    And nothing scrolls sideways on a phone

  Scenario: An account still running servers is not disconnected, and says why
    Given the team has a Hetzner account in "nbg1" with a server in it
    When I open the servers signed in as "octocat"
    And I try to disconnect hetzner
    Then the dialog says "hetzner still runs servers Weft made: destroy them first"
    And the dialog shows "weft servers destroy <id>" as code, as the API wrote it between backticks
    And the API lists hetzner in "nbg1" with up to 2 servers

  Scenario: The servers page with a cloud account reads well for everyone, on a desktop and on a phone
    Given the team has a Hetzner account in "nbg1" with a server in it
    When I open the servers signed in as "octocat"
    Then axe finds nothing wrong at desktop and phone widths
    And nothing scrolls sideways on a phone

  Scenario: With two cloud accounts, each one's autoscaling says whose it is
    Given the team has a Hetzner account in "nbg1" with a server in it
    And the team has a DigitalOcean account in "fra1" too
    When I open the servers signed in as "octocat"
    Then one choice each is named "Autoscaling in Hetzner" and "Autoscaling in DigitalOcean"
    And axe finds nothing wrong at desktop and phone widths
    And nothing scrolls sideways on a phone

  Scenario: A DigitalOcean account shows copyable firewall tags for Managed DB trusted sources
    Given the team has a DigitalOcean account in "fra1"
    When I open the servers signed in as "octocat"
    Then digitalocean's account shows the firewall tags "weft" and "weft-team-team_default"
    And copying each DigitalOcean firewall tag puts it on the clipboard
    And the API lists digitalocean firewall tags "weft" and "weft-team-team_default"
    And axe finds nothing wrong at desktop and phone widths
    And nothing scrolls sideways on a phone
