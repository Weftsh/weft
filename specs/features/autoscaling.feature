Feature: Servers scale with load
  Connect a cloud account once, with the most servers Weft may run there, and Weft adds a server when apps
  fill the ones there are, and says what it did and why in the activity log. A dry run only says what it
  would do. A server Weft made is drained and destroyed once the load is low: its apps move to the team's
  other servers first, one at a time, unless one fits nowhere or is a production that a custom domain reaches
  by that server's address, which only its owner can point elsewhere (decision 0071). Servers the team
  connected itself are never removed (decision 0025). A server whose agent never calls in is given up on and destroyed, and a server
  whose creation went unanswered is found by asking the cloud, so none is billed unseen or made twice
  (decision 0038).

  Background:
    Given the control plane is running
    And I ran `weft projects create shop --repo acme/shop`
    And the repository acme/shop builds with "mkdir -p out && echo built > out/index.html" into "out"

  Scenario: A server is added when apps fill the ones there are, and the activity log says why
    Given a server with 600 MB is connected
    And I ran `weft clouds connect hetzner --region fra1 --max-servers 2` with the hetzner token "provider-token"
    And I ran `weft deploy shop`
    And the server took its next job
    When the autoscaler looks at the pool
    And I run `weft activity`
    Then it prints "autoscaler: added srv_"
    And it prints "apps set aside 512 of 600 MB on active servers (85%), above 80%"
    And `weft servers list` shows the new server as "provisioning"

  Scenario: A server added near the account's limit says so once, with the command that raises it
    Given a server with 600 MB is connected
    And I ran `weft clouds connect hetzner --region fra1 --max-servers 2` with the hetzner token "provider-token"
    And I ran `weft deploy shop`
    And the server took its next job
    When the autoscaler looks at the pool
    And I run `weft activity`
    Then it prints "in hetzner, near its limit: 1 of 2 servers, so one more and Weft adds no more; raise it with `weft clouds limit hetzner 4`"

  Scenario: A dry run says what it would do, and does nothing
    Given a server with 600 MB is connected
    And I ran `weft clouds connect hetzner --region fra1 --max-servers 2` with the hetzner token "provider-token"
    And I ran `weft clouds scaling hetzner dry-run`
    And I ran `weft deploy shop`
    And the server took its next job
    When the autoscaler looks at the pool
    And I run `weft activity`
    Then it prints "would add a server in hetzner"
    And the cloud holds no servers of Weft's

  Scenario: With room to spare, nothing is added
    Given a server with 4096 MB is connected
    And I ran `weft clouds connect hetzner --region fra1 --max-servers 2` with the hetzner token "provider-token"
    And I ran `weft deploy shop`
    And the server took its next job
    When the autoscaler looks at the pool
    And I run `weft activity`
    Then it does not print "autoscaler:"
    And the cloud holds no servers of Weft's

  Scenario: A server Weft made that runs no apps is drained, then destroyed
    Given a server with 4096 MB is connected
    And the server took its next job
    And I ran `weft clouds connect hetzner --region fra1 --max-servers 2` with the hetzner token "provider-token"
    And I ran `weft servers create hetzner`
    And the server Weft made calls in with 4096 MB
    When the autoscaler looks at the pool
    And the autoscaler looks at the pool
    And I run `weft activity`
    Then it prints "draining srv_"
    And it prints "destroyed srv_"
    And the cloud holds no servers of Weft's
    And `weft servers list` shows the new server as "removed"

  Scenario: A server running an app is not destroyed, even by hand
    Given a server with 600 MB is connected
    And I ran `weft clouds connect hetzner --region fra1 --max-servers 2` with the hetzner token "provider-token"
    And I ran `weft servers create hetzner`
    And the server Weft made calls in with 8192 MB
    And I ran `weft deploy shop`
    And the server Weft made asks for work
    When I try to destroy the server Weft made
    Then the command fails with exit code 6
    And it says "still runs 1 app(s): drain it first"

  Scenario: A server whose agent never calls in is given up on and destroyed, and scaling carries on
    Given a server with 4096 MB is connected
    And the server took its next job
    And I ran `weft clouds connect hetzner --region fra1 --max-servers 2` with the hetzner token "provider-token"
    And I ran `weft servers create hetzner`
    When 16 minutes pass
    And the autoscaler looks at the pool
    And the autoscaler looks at the pool
    And I run `weft activity`
    Then it prints "gave up on srv_"
    And it prints "never called in within 15 minutes"
    And it prints "destroyed srv_"
    And the cloud holds no servers of Weft's

  Scenario: A server Weft made that runs apps is drained by moving them to the team's other servers
    Given a server with 4096 MB is connected
    And the server took its next job
    And I ran `weft clouds connect hetzner --region fra1 --max-servers 2` with the hetzner token "provider-token"
    And I ran `weft servers create hetzner`
    And the server Weft made calls in with 8192 MB
    And I ran `weft deploy shop`
    And the server Weft made asks for work
    When the autoscaler looks at the pool
    And I run `weft activity`
    Then it prints "its apps move to the team's other servers, one at a time"
    And it prints "moving shop's production from srv_"
    And `weft servers list` shows the new server as "draining"

  Scenario: A server made while the cloud's answer was lost is found, and never made twice
    Given a server with 4096 MB is connected
    And the server took its next job
    And I ran `weft clouds connect hetzner --region fra1 --max-servers 1` with the hetzner token "provider-token"
    And the cloud will make the next server but lose its answer
    When I run `weft servers create hetzner`
    Then the command fails with exit code 7 saying "may have been made: it keeps its place under the limit"
    When I run `weft servers create hetzner`
    Then it says "at its limit of 1"
    And the cloud holds 1 server of Weft's
    When 11 minutes pass
    And the autoscaler looks at the pool
    And I run `weft activity`
    Then it prints "found srv_"
    And the cloud holds 1 server of Weft's

