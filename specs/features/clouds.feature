Feature: Servers in your own cloud account
  Connect a DigitalOcean, Hetzner or Vultr account once, with a token, and Weft creates servers in it that
  install themselves on their first boot, with no SSH. Weft runs at most the servers the account allows, keeps
  the token sealed, and removes only the servers it made (decision 0021).

  Background:
    Given the control plane is running

  Scenario: A connected account gets a server that installs Weft on its first boot
    Given I ran `weft clouds connect hetzner --region fra1 --max-servers 2` with the hetzner token "provider-token"
    When I run `weft servers create hetzner`
    Then the command succeeds
    And it prints "It installs Weft as it first boots"
    And the new server's first boot installs Weft for it
    And `weft servers list` shows the new server as "provisioning"

  Scenario: A token the cloud refuses connects nothing
    When I run `weft clouds connect digitalocean --region fra1 --max-servers 2` with the digitalocean token "wrong"
    Then the command fails with exit code 3
    And it says "refused the token"

  Scenario: Weft stops at the account's limit
    Given I ran `weft clouds connect vultr --region fra1 --max-servers 1` with the vultr token "provider-token"
    And I ran `weft servers create vultr`
    When I run `weft servers create vultr`
    Then the command fails with exit code 6
    And it says "its limit"

  Scenario: A server Weft made is destroyed, and then the account can be let go
    Given I ran `weft clouds connect hetzner --region fra1 --max-servers 2` with the hetzner token "provider-token"
    And I ran `weft servers create hetzner`
    When I run `weft clouds disconnect hetzner`
    Then the command fails with exit code 6
    And it says "destroy them first"
    When I destroy the server Weft made
    And I run `weft clouds disconnect hetzner`
    Then the command succeeds
    And the cloud holds no servers of Weft's
