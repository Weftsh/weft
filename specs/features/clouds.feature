Feature: Servers in your own cloud account
  Connect a DigitalOcean, Hetzner or Vultr account once, with a token, and Weft creates servers in it that
  install themselves on their first boot, with no SSH. Weft says what token to make, as narrow as each provider
  allows, checks the region with the provider before keeping anything, runs at most the servers the account allows,
  keeps the token sealed, and removes only the servers it made (decisions 0021, 0171). The limit says what it costs a month at
  most, at the provider's own price; one server short of it, the account says so, and the limit is raised with one
  command, never below the servers Weft runs there (decision 0073).

  Background:
    Given the control plane is running

  Scenario: A connected account gets a server that installs Weft on its first boot
    Given I ran `weft clouds connect hetzner --region fsn1 --max-servers 2` with the hetzner token "provider-token"
    When I run `weft servers create hetzner`
    Then the command succeeds
    And it prints "It installs Weft as it first boots"
    And the new server's first boot installs Weft for it
    And the key in the new server's first boot is an install key, never the server's own
    And `weft servers list` shows the new server as "provisioning"

  Scenario: A server Weft creates is locked down on its first boot
    Given I ran `weft clouds connect hetzner --region fsn1 --max-servers 2` with the hetzner token "provider-token"
    When I run `weft servers create hetzner`
    Then the new server's first boot lets nothing reach it but SSH and its router
    And it signs in over SSH by key alone, and takes its security updates by itself

  Scenario: A token the cloud refuses connects nothing, and says what token to make
    When I run `weft clouds connect digitalocean --region fra1 --max-servers 2` with the digitalocean token "wrong"
    Then the command fails with exit code 3
    And it says "digitalocean refused the token"
    And it says "A personal access token with custom scopes: droplet:create, droplet:read, droplet:delete"
    When I run `weft clouds list`
    Then it prints "No cloud accounts."

  Scenario: A region the provider does not have connects nothing, and names those it has
    When I run `weft clouds connect hetzner --region fra1 --max-servers 2` with the hetzner token "provider-token"
    Then the command fails with exit code 3
    And it says "`fra1` is not a region where hetzner makes Weft's servers (cx22): it has fsn1, hel1 and nbg1"
    When I run `weft clouds list`
    Then it prints "No cloud accounts."

  Scenario: Weft stops at the account's limit
    Given I ran `weft clouds connect vultr --region ewr --max-servers 1` with the vultr token "provider-token"
    And I ran `weft servers create vultr`
    When I run `weft servers create vultr`
    Then the command fails with exit code 6
    And it says "its limit"

  Scenario: A server Weft made is destroyed, and then the account can be let go
    Given I ran `weft clouds connect hetzner --region fsn1 --max-servers 2` with the hetzner token "provider-token"
    And I ran `weft servers create hetzner`
    When I run `weft clouds disconnect hetzner`
    Then the command fails with exit code 6
    And it says "destroy them first"
    When I destroy the server Weft made
    And I run `weft clouds disconnect hetzner`
    Then the command succeeds
    And the cloud holds no servers of Weft's

  Scenario: Connecting an account says the most it can cost a month
    When I run `weft clouds connect hetzner --region fsn1 --max-servers 5` with the hetzner token "provider-token"
    Then the command succeeds
    And it prints "Weft may run up to 5 servers there, about €22.55 a month at most: €4.51 each"

  Scenario: An account one server short of its limit says so, and is raised with one command
    Given I ran `weft clouds connect hetzner --region fsn1 --max-servers 2` with the hetzner token "provider-token"
    And I ran `weft servers create hetzner`
    When I run `weft clouds list`
    Then it prints "hetzner is near its limit, 1 of 2: one more server and Weft adds no more: raise it with `weft clouds limit hetzner 4`"
    When I run `weft clouds limit hetzner 4`
    Then the command succeeds
    And it prints "hetzner may now run up to 4 servers, about €18.04 a month at most: €4.51 each"
    When I run `weft activity`
    Then it prints "clouds.limit /v1/clouds/hetzner/limit"

  Scenario: A limit is never set below the servers Weft runs in the account
    Given I ran `weft clouds connect hetzner --region fsn1 --max-servers 3` with the hetzner token "provider-token"
    And I ran `weft servers create hetzner`
    And I ran `weft servers create hetzner`
    When I run `weft clouds limit hetzner 1`
    Then the command fails with exit code 6
    And it says "hetzner runs 2 of Weft's servers: set at least 2, or remove servers first"

  Scenario: A cloud that does not say what a server costs leaves the cost unknown, and the account connected
    Given the cloud does not say what its servers cost
    When I run `weft clouds connect hetzner --region fsn1 --max-servers 3` with the hetzner token "provider-token"
    Then the command succeeds
    And it prints "hetzner did not say what one costs a month"

  Scenario: An account connected without a size makes servers of the size Weft picks
    Given I ran `weft clouds connect hetzner --region fsn1 --max-servers 2` with the hetzner token "provider-token"
    When I run `weft servers create hetzner`
    Then the command succeeds
    And the new server was made of the size "cx22"

  Scenario: A team picks the server size when connecting, and the servers Weft makes there are of it
    When I run `weft clouds sizes-for hetzner --region fsn1` with the hetzner token "provider-token"
    Then the command succeeds
    And it prints "hetzner in fsn1: the size Weft picks is cx22"
    And it prints "cx32"
    And it does not print "cx42"
    When I run `weft clouds connect hetzner --region fsn1 --max-servers 2 --size cx32` with the hetzner token "provider-token"
    Then the command succeeds
    When I run `weft clouds sizes hetzner`
    Then it prints "this account makes servers of cx32"
    When I run `weft servers create hetzner`
    Then the command succeeds
    And the new server was made of the size "cx32"

  Scenario: A team changes a connected account's server size, for the servers made after
    Given I ran `weft clouds connect hetzner --region nbg1 --max-servers 3` with the hetzner token "provider-token"
    And I ran `weft servers create hetzner`
    When I run `weft clouds size hetzner cx42`
    Then the command succeeds
    And it prints "hetzner now makes servers of cx42 from now on"
    And the server made before was made of the size "cx22"
    When I run `weft servers create hetzner`
    Then the command succeeds
    And the new server was made of the size "cx42"
    When I run `weft clouds size hetzner ""`
    Then the command succeeds
    When I run `weft servers create hetzner`
    Then the new server was made of the size "cx22"

  Scenario: A size the provider does not offer in the region is refused, and nothing changes
    Given I ran `weft clouds connect hetzner --region fsn1 --max-servers 2` with the hetzner token "provider-token"
    When I run `weft clouds size hetzner cx42`
    Then the command fails with exit code 3
    And it says "`cx42` is not a size hetzner offers in fsn1"
    When I run `weft clouds connect hetzner --region fsn1 --max-servers 2 --size "cx 32"` with the hetzner token "provider-token"
    Then the command fails with exit code 3
    And it says "is not a size name"
    When I run `weft servers create hetzner`
    Then the new server was made of the size "cx22"
