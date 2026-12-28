Feature: Edge mode: one address for every app of a team, which survives a server
  A team whose servers are in a connected cloud account can give every app one address that never changes: the
  provider's floating address, starting on one online production server (the holder) and automatically adding a
  standby when a second online production server joins. Every name points at it, and when the holder stops, the
  standby takes the address (decision 0086). Servers here are named by the memory each
  reported, since their ids come from a counter every scenario shares: "the 4096 MB server" stands for its id.

  Background:
    Given the control plane is running
    And the control plane answers DNS for its domains
    And I ran `weft clouds connect hetzner --region fsn1 --max-servers 4` with the hetzner token "provider-token"
    And I ran `weft projects create shop --repo acme/shop`
    And the repository acme/shop builds with "mkdir -p out && echo built > out/index.html" into "out"

  Scenario: Turning edge mode on puts one address on two servers, and every name points at it
    Given the servers Weft made in hetzner have called in with 4096 and 2048 MB
    And a server at 95.217.0.10 with 8192 MB is connected
    And I ran `weft deploy shop`
    And the server took its next job
    And "shop.weft.test" resolves to 95.217.0.10
    When I run `weft edge enable --cloud hetzner`
    Then it prints "every app answers at 95.217.0.50"
    And it prints "held by the 4096 MB server, with the 2048 MB server standing by", each server by its id
    And the cloud routes 95.217.0.50 to the 4096 MB server
    And "shop.weft.test" resolves to 95.217.0.50
    And "main--shop.preview.test" resolves to 95.217.0.50
    And `weft activity` says once "edge mode is on: every app answers at 95.217.0.50, held by the 4096 MB server", each server by its id

  Scenario: Edge mode turns on with one server and automatically assigns a standby when a second server joins
    Given the servers Weft made in hetzner have called in with 4096 MB
    And a server at 95.217.0.10 with 8192 MB is connected
    And I ran `weft deploy shop`
    And the server took its next job
    When I run `weft edge enable --cloud hetzner`
    Then it prints "every app answers at 95.217.0.50"
    And it prints "held by the 4096 MB server, with nothing standing by (single-server mode", each server by its id
    And the cloud routes 95.217.0.50 to the 4096 MB server
    And "shop.weft.test" resolves to 95.217.0.50
    And `weft activity` says once "edge mode is on: every app answers at 95.217.0.50, held by the 4096 MB server", each server by its id
    When another server Weft made in hetzner calls in with 2048 MB
    And Weft looks at its servers
    Then `weft edge` says "held by the 4096 MB server, with the 2048 MB server standing by (HA standby active)", each server by its id
    And the cloud routes 95.217.0.50 to the 4096 MB server
    And `weft activity` says once "the 2048 MB server stands by for the edge address 95.217.0.50", each server by its id

  Scenario: Edge mode needs at least one online production server in the account
    When I run `weft edge enable --cloud hetzner`
    Then the command fails with exit code 6
    And it says "edge mode needs at least one of your servers in hetzner that is online and takes production: none are"
    And the cloud holds no edge address of Weft's

  Scenario: A server connected over SSH cannot hold the address
    Given a server is connected
    When I run `weft edge enable --cloud hetzner`
    Then the command fails with exit code 6
    And it says "edge mode needs at least one of your servers in hetzner that is online and takes production: none are"

  Scenario: Edge mode is turned on only in a cloud account that is connected
    When I run `weft edge enable --cloud digitalocean`
    Then the command fails with exit code 5
    And it says "digitalocean is not connected"

  Scenario: When the holder goes quiet and its router does not answer either, the standby takes the address
    Given the servers Weft made in hetzner have called in with 4096 and 2048 MB
    And I ran `weft edge enable --cloud hetzner`
    When the 4096 MB server's agent stops calling for two minutes
    And the 4096 MB server's router does not answer either
    And Weft looks at its servers
    Then the cloud routes 95.217.0.50 to the 2048 MB server
    And `weft edge` says "held by the 2048 MB server, with nothing standing by", each server by its id
    And `weft activity` says once "the 2048 MB server took the edge address 95.217.0.50 from the 4096 MB server: the 4096 MB server went offline and its router was not reached", each server by its id

  Scenario: A holder whose agent alone is quiet keeps the address for five minutes, as its router answers visitors
    Given the servers Weft made in hetzner have called in with 4096 and 2048 MB
    And I ran `weft edge enable --cloud hetzner`
    When the 4096 MB server's agent stops calling for two minutes
    And Weft looks at its servers
    Then the cloud routes 95.217.0.50 to the 4096 MB server
    And `weft edge` says "held by the 4096 MB server, with the 2048 MB server standing by", each server by its id
    When the 4096 MB server's agent stops calling for three minutes
    And Weft looks at its servers
    Then the cloud routes 95.217.0.50 to the 2048 MB server
    And `weft activity` says once "the 2048 MB server took the edge address 95.217.0.50 from the 4096 MB server: the 4096 MB server's agent has not called for 5 minutes", each server by its id

  Scenario: While no server's agent calls, the names stay at the edge address of a holder whose router answers
    Given the servers Weft made in hetzner have called in with 4096 and 2048 MB
    And a server at 95.217.0.10 with 8192 MB is connected
    And I ran `weft deploy shop`
    And the server took its next job
    And I ran `weft edge enable --cloud hetzner`
    When no server's agent calls for ten minutes
    And Weft looks at its servers
    Then "shop.weft.test" resolves to 95.217.0.50
    And the cloud routes 95.217.0.50 to the 4096 MB server
    When the 4096 MB server's router does not answer either
    And Weft looks at its servers
    Then the cloud routes 95.217.0.50 to the 2048 MB server
    And "shop.weft.test" resolves to 95.217.0.50
    When the 2048 MB server's router does not answer either
    And Weft looks at its servers
    Then "shop.weft.test" resolves to 95.217.0.10

  Scenario: When the holder's router stops, the standby takes the address
    Given the servers Weft made in hetzner have called in with 4096 and 2048 MB
    And I ran `weft edge enable --cloud hetzner`
    When the 4096 MB server's agent says its router is down
    And Weft looks at its servers
    Then the cloud routes 95.217.0.50 to the 2048 MB server
    And `weft activity` says once "the 2048 MB server took the edge address 95.217.0.50 from the 4096 MB server: the 4096 MB server's router stopped answering", each server by its id

  Scenario: While no server can hold the address, every name points at its own server again
    Given the servers Weft made in hetzner have called in with 4096 and 2048 MB
    And a server at 95.217.0.10 with 8192 MB is connected
    And I ran `weft deploy shop`
    And the server took its next job
    And I ran `weft edge enable --cloud hetzner`
    When the 4096 MB server's agent says its router is down
    And the 2048 MB server's agent says its router is down
    And Weft looks at its servers
    Then "shop.weft.test" resolves to 95.217.0.10
    And `weft edge` says "held by no server: none in hetzner can hold it now, so each app answers at its own server's address until one can", each server by its id
    And `weft activity` says once "no server can take the edge address 95.217.0.50", each server by its id
    When the 2048 MB server's agent calls in
    And Weft looks at its servers
    Then "shop.weft.test" resolves to 95.217.0.50
    And the cloud routes 95.217.0.50 to the 2048 MB server

  Scenario: A third server stands by once the standby has taken the address
    Given the servers Weft made in hetzner have called in with 4096, 2048 and 1024 MB
    And I ran `weft edge enable --cloud hetzner`
    When the 4096 MB server's agent stops calling for two minutes
    And the 4096 MB server's router does not answer either
    And Weft looks at its servers
    Then `weft edge` says "held by the 2048 MB server, with the 1024 MB server standing by", each server by its id

  Scenario: A server that has not fetched its routing table takes the address after one that has
    Given the servers Weft made in hetzner have called in with 4096, 2048 and 1024 MB
    And I ran `weft edge enable --cloud hetzner`
    When another server Weft made in hetzner calls in with 3072 MB and cannot fetch its routing table
    And the 4096 and 2048 MB servers stop
    And Weft looks at its servers
    Then the cloud routes 95.217.0.50 to the 1024 MB server
    And `weft edge` says "held by the 1024 MB server, with the 3072 MB server standing by", each server by its id

  Scenario: A draining holder hands the address on before it is removed
    Given the servers Weft made in hetzner have called in with 4096, 2048 and 1024 MB
    And I ran `weft edge enable --cloud hetzner`
    When I drain the 4096 MB server
    And Weft looks at its servers
    Then the cloud routes 95.217.0.50 to the 2048 MB server
    And `weft edge` says "held by the 2048 MB server, with the 1024 MB server standing by", each server by its id

  Scenario: A draining holder goes on passing requests while the cloud has not moved the address
    Given the servers Weft made in hetzner have called in with 4096 and 2048 MB
    And a server at 95.217.0.10 with 8192 MB is connected
    And I ran `weft deploy shop`
    And the server took its next job
    And I ran `weft edge enable --cloud hetzner`
    When I drain the 4096 MB server
    And Weft looks at the edge, and the cloud does not answer when it is asked to move the address
    Then `weft edge` says "held by the 2048 MB server, with nothing standing by", each server by its id
    And the cloud routes 95.217.0.50 to the 4096 MB server
    And the 8192 MB server's routing table believes the visitor's address from the 4096 and 2048 MB servers
    When the 4096 MB server asks for its routing table
    Then it carries the edge address 95.217.0.50
    And it passes shop.weft.test to 95.217.0.10
    When Weft looks at its servers
    And Weft looks at its servers
    Then the cloud routes 95.217.0.50 to the 2048 MB server
    When the 4096 MB server asks for its routing table
    Then it carries no edge address

  Scenario: The autoscaler removes an old holder only once the cloud has moved the address
    Given the servers Weft made in hetzner have called in with 4096 and 2048 MB
    And a server at 95.217.0.10 with 8192 MB is connected
    And I ran `weft edge enable --cloud hetzner`
    When I drain the 4096 MB server
    And Weft looks at the edge, and the cloud does not answer when it is asked to move the address
    And the autoscaler looks at the pool
    And I run `weft deploy shop`
    And the server takes its next job
    And the 4096 MB server asks for its routing table
    Then the cloud routes 95.217.0.50 to the 4096 MB server
    And it carries the edge address 95.217.0.50
    And it passes shop.weft.test to 95.217.0.10
    When Weft looks at its servers
    And Weft looks at its servers
    And the autoscaler looks at the pool
    Then the cloud routes 95.217.0.50 to the 2048 MB server
    And `weft activity` says once "destroyed the 4096 MB server", each server by its id

  Scenario: A server a person removes goes on passing requests until the cloud has moved the address
    Given the servers Weft made in hetzner have called in with 4096 and 2048 MB
    And a server at 95.217.0.10 with 8192 MB is connected
    And I ran `weft edge enable --cloud hetzner`
    When I destroy the 4096 MB server
    Then the command fails with exit code 6
    And it says "it answers there until the cloud has moved it to another server"
    When Weft looks at the edge, and the cloud does not answer when it is asked to move the address
    And I run `weft deploy shop`
    And the server takes its next job
    And the 4096 MB server asks for its routing table
    Then the cloud routes 95.217.0.50 to the 4096 MB server
    And it passes shop.weft.test to 95.217.0.10
    When Weft looks at its servers
    And Weft looks at its servers
    And I destroy the 4096 MB server
    Then the command succeeds
    And the cloud routes 95.217.0.50 to the 2048 MB server

  Scenario: Weft removes no server the edge names when the pool has room to spare
    Given the servers Weft made in hetzner have called in with 4096, 2048 and 1024 MB
    And I ran `weft edge enable --cloud hetzner`
    When the autoscaler looks at the pool
    Then `weft activity` says once "autoscaler: draining the 1024 MB server, which runs no apps, to remove it", each server by its id
    And `weft edge` says "held by the 4096 MB server, with the 2048 MB server standing by", each server by its id
    When the autoscaler looks at the pool
    Then `weft activity` says once "destroyed the 1024 MB server", each server by its id

  Scenario: The edge servers pass on requests for apps that run elsewhere
    Given the servers Weft made in hetzner have called in with 4096 and 2048 MB
    And a server at 95.217.0.10 with 8192 MB is connected
    And I ran `weft deploy shop`
    And the server took its next job
    And I ran `weft domains add shop shop.co.uk`
    And I ran `weft edge enable --cloud hetzner`
    When the 4096 MB server asks for its routing table
    Then it carries the edge address 95.217.0.50
    And it passes shop.weft.test to 95.217.0.10
    And it passes shop.co.uk to 95.217.0.10
    And the 8192 MB server's routing table believes the visitor's address from the 4096 and 2048 MB servers
    And the 8192 MB server's routing table knows the 4096 and 2048 MB servers' routers by their keys

  Scenario: Every server is told where the edge address is once it was read there, also after it moved
    Given the servers Weft made in hetzner have called in with 4096 and 2048 MB
    And a server at 95.217.0.10 with 8192 MB is connected
    And I ran `weft edge enable --cloud hetzner`
    Then the 8192 MB server's routing table says the edge address is at no server
    When Weft looks at its servers
    Then the 8192 MB server's routing table says the edge address is at the 4096 MB server
    When I drain the 4096 MB server
    And Weft looks at its servers
    Then the cloud routes 95.217.0.50 to the 2048 MB server
    And the 8192 MB server's routing table says the edge address is at no server
    When Weft looks at its servers
    Then the 8192 MB server's routing table says the edge address is at the 2048 MB server

  Scenario: A server that may come to hold the address can pass on every app before anything fails
    Given the servers Weft made in hetzner have called in with 4096, 2048 and 1024 MB
    And a server at 95.217.0.10 with 8192 MB is connected
    And I ran `weft deploy shop`
    And the server took its next job
    And I ran `weft edge enable --cloud hetzner`
    When the 1024 MB server asks for its routing table
    Then it carries the edge address 95.217.0.50
    And it passes shop.weft.test to 95.217.0.10
    And the 8192 MB server's routing table believes the visitor's address from the 2048 and 1024 MB servers
    And the 8192 MB server's routing table knows the 2048 and 1024 MB servers' routers by their keys
    And `weft edge` says "held by the 4096 MB server, with the 2048 MB server standing by", each server by its id

  Scenario: The edge servers pass a spread production's visitors to each of its servers in turn
    Given the servers Weft made in hetzner have called in with 4096 and 2048 MB, taking spreads
    And a server at 95.217.0.10 with 8192 MB is connected
    And I ran `weft deploy shop`
    And the server took its next job
    And I ran `weft edge enable --cloud hetzner`
    And shop's production serves on the 2048 MB server too
    When the 4096 MB server asks for its routing table
    Then it passes shop.weft.test to 95.217.0.10, then 198.51.100.2, in turn
    And it passes main--shop.preview.test to 95.217.0.10, then 198.51.100.2, in turn
    When the 2048 MB server asks for its routing table
    Then it passes shop.weft.test to 95.217.0.10, answering its own turn
    And it passes main--shop.preview.test to 95.217.0.10, answering its own turn

  Scenario: An edge server whose spread starts or leaves passes the production's visitors to the servers serving it
    Given the servers Weft made in hetzner have called in with 4096 and 2048 MB, taking spreads
    And a server at 95.217.0.10 with 8192 MB is connected
    And I ran `weft deploy shop`
    And the server took its next job
    And I ran `weft edge enable --cloud hetzner`
    And shop's production starts on the 2048 MB server too
    When the 2048 MB server asks for its routing table
    Then it passes shop.weft.test to 95.217.0.10
    When shop's production serves on the 2048 MB server, and then leaves it
    And the 2048 MB server asks for its routing table
    Then it passes shop.weft.test to 95.217.0.10

  Scenario: A custom domain's record points at the edge address
    Given the servers Weft made in hetzner have called in with 4096 and 2048 MB
    And I ran `weft edge enable --cloud hetzner`
    When I run `weft domains add shop shop.co.uk`
    Then it says to make the record "A @ 95.217.0.50"

  Scenario: A server that cannot add the address to itself is not chosen
    Given the servers Weft made in hetzner have called in with 4096, 2048 and 1024 MB
    And the 4096 MB server's agent cannot add an edge address to its server
    When I run `weft edge enable --cloud hetzner`
    Then it prints "held by the 2048 MB server, with the 1024 MB server standing by", each server by its id

  Scenario: A cloud account is not disconnected while it holds the edge address, which only its token gives back
    Given the servers Weft made in hetzner have called in with 4096 and 2048 MB
    And I ran `weft edge enable --cloud hetzner`
    When I run `weft clouds disconnect hetzner`
    Then the command fails with exit code 6
    And it says "hetzner holds the edge address 95.217.0.50, which only its token gives back: turn edge mode off with `weft edge disable` first"
    When I run `weft edge disable`
    And I run `weft clouds disconnect hetzner`
    Then the command fails with exit code 6
    And it says "hetzner holds the edge address 95.217.0.50, which only its token gives back: it is given back at 1970-01-01 00:03 UTC, and the account can be disconnected then"
    And `weft edge` shows "95.217.0.50 is given back to hetzner at 1970-01-01 00:03 UTC"

  Scenario: Turning edge mode off points every name back at its server, then gives the address back
    Given the servers Weft made in hetzner have called in with 4096 and 2048 MB
    And a server at 95.217.0.10 with 8192 MB is connected
    And I ran `weft deploy shop`
    And the server took its next job
    And I ran `weft edge enable --cloud hetzner`
    When I run `weft edge disable`
    Then it prints "95.217.0.50 is given back to hetzner"
    And "shop.weft.test" resolves to 95.217.0.10
    And the cloud routes 95.217.0.50 to the 4096 MB server
    When 2 minutes pass
    And Weft looks at its servers
    Then the cloud holds no edge address of Weft's
    And `weft edge` shows "Edge mode is off"

  Scenario: A team reads once why its edge address is still billed, while the DNS provider refuses one of its names
    Given a DNS provider publishes Weft's names in place of the control plane
    And the servers Weft made in hetzner have called in with 4096 and 2048 MB
    And a server at 95.217.0.10 with 8192 MB is connected
    And I ran `weft deploy shop`
    And the server took its next job
    And I ran `weft edge enable --cloud hetzner`
    And Weft publishes its names at the DNS provider
    When the DNS provider refuses every change of shop.weft.test
    And I run `weft edge disable`
    And Weft publishes its names at the DNS provider
    Then `weft activity` says nothing of an address that is not given back
    When 10 minutes pass
    And Weft publishes its names at the DNS provider
    And Weft publishes its names at the DNS provider
    And Weft looks at its servers
    Then `weft activity` says once "95.217.0.50 is not given back yet: 1 of Weft's names still leads there"
    And `weft edge` shows "95.217.0.50 is given back to hetzner two minutes after the last of Weft's names has left it"
    And the cloud routes 95.217.0.50 to the 4096 MB server
    When the DNS provider takes changes of shop.weft.test again
    And Weft publishes its names at the DNS provider
    And 2 minutes pass
    And Weft looks at its servers
    Then the cloud holds no edge address of Weft's
