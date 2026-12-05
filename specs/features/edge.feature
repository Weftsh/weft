Feature: Edge mode: one address for every app of a team, which survives a server
  A team whose servers are in a connected cloud account can give every app one address that never changes: the
  provider's floating address, on two of its servers, the holder and the standby. Every name points at it, and when
  the holder stops, the standby takes the address (decision 0086).

  Background:
    Given the control plane is running
    And the control plane answers DNS for its domains
    And I ran `weft clouds connect hetzner --region fra1 --max-servers 3` with the hetzner token "provider-token"
    And I ran `weft projects create shop --repo acme/shop`

  @pending
  Scenario: Turning edge mode on puts one address on two servers, and every name points at it
    Given the servers Weft made in hetzner have called in with 4096 and 2048 MB
    And the repository acme/shop is an app that answers "hello"
    And I ran `weft deploy shop`
    And the server took its next job
    When I run `weft edge enable --cloud hetzner`
    Then it prints "203.0.113.50"
    And it prints "held by srv_1, with srv_2 standing by"
    And the cloud routes 203.0.113.50 to srv_1
    And "shop.weft.test" resolves to 203.0.113.50
    And "main--shop.preview.test" resolves to 203.0.113.50
    And `weft activity` says once "edge mode is on: every app answers at 203.0.113.50, held by srv_1"

  @pending
  Scenario: Edge mode needs two servers in the account that can hold the address
    Given the servers Weft made in hetzner have called in with 4096 MB
    When I run `weft edge enable --cloud hetzner`
    Then the command fails with exit code 3
    And it says "edge mode needs two of your servers in hetzner that are online and take production: 1 is"
    And the cloud holds no edge address of Weft's

  @pending
  Scenario: A server connected over SSH cannot hold the address
    Given a server is connected
    When I run `weft edge enable --cloud digitalocean`
    Then the command fails with exit code 5
    And it says "no digitalocean account is connected"

  @pending
  Scenario: When the holder goes quiet, the standby takes the address
    Given the servers Weft made in hetzner have called in with 4096 and 2048 MB
    And I ran `weft edge enable --cloud hetzner`
    When srv_1's agent stops calling
    And 2 minutes pass
    And Weft looks at its servers
    Then the cloud routes 203.0.113.50 to srv_2
    And `weft edge` says "held by srv_2"
    And `weft activity` says once "srv_2 took the edge address 203.0.113.50 from srv_1: srv_1 went offline"

  @pending
  Scenario: When the holder's router stops, the standby takes the address
    Given the servers Weft made in hetzner have called in with 4096 and 2048 MB
    And I ran `weft edge enable --cloud hetzner`
    When srv_1's agent says its router is down
    And Weft looks at its servers
    Then the cloud routes 203.0.113.50 to srv_2
    And `weft activity` says once "srv_2 took the edge address 203.0.113.50 from srv_1: srv_1's router stopped answering"

  @pending
  Scenario: A third server stands by once the standby has taken the address
    Given the servers Weft made in hetzner have called in with 4096, 2048 and 1024 MB
    And I ran `weft edge enable --cloud hetzner`
    When srv_1's agent stops calling
    And 2 minutes pass
    And Weft looks at its servers
    Then `weft edge` says "held by srv_2, with srv_3 standing by"

  @pending
  Scenario: A draining holder hands the address on before it is removed
    Given the servers Weft made in hetzner have called in with 4096, 2048 and 1024 MB
    And I ran `weft edge enable --cloud hetzner`
    When I run `weft servers drain srv_1`
    And Weft looks at its servers
    Then the cloud routes 203.0.113.50 to srv_2
    And `weft edge` says "held by srv_2, with srv_3 standing by"

  @pending
  Scenario: The edge servers pass on requests for apps that run elsewhere
    Given the servers Weft made in hetzner have called in with 4096, 2048 and 1024 MB
    And srv_3 runs shop's production
    And I ran `weft edge enable --cloud hetzner`
    When srv_1 asks for its routing table
    Then it passes shop.weft.test to srv_3's address
    And srv_3's routing table believes the visitor's address from srv_1 and srv_2

  @pending
  Scenario: A custom domain's record points at the edge address
    Given the servers Weft made in hetzner have called in with 4096 and 2048 MB
    And I ran `weft edge enable --cloud hetzner`
    When I run `weft domains add shop example.com`
    Then it says "an A record for example.com to 203.0.113.50"

  @pending
  Scenario: A server that cannot add the address to itself is not chosen
    Given the servers Weft made in hetzner have called in with 4096, 2048 and 1024 MB
    And srv_1's agent cannot add an edge address to its server
    When I run `weft edge enable --cloud hetzner`
    Then it prints "held by srv_2, with srv_3 standing by"

  @pending
  Scenario: Turning edge mode off points every name back at its server, then gives the address back
    Given the servers Weft made in hetzner have called in with 4096 and 2048 MB
    And the repository acme/shop is an app that answers "hello"
    And I ran `weft deploy shop`
    And the server took its next job
    And I ran `weft edge enable --cloud hetzner`
    When I run `weft edge disable`
    Then the command succeeds
    And "shop.weft.test" resolves to srv_1's address
    And the cloud holds no edge address of Weft's
