Feature: Servers scale with load
  Connect a cloud account once, with the most servers Weft may run there, and Weft adds a server when apps
  fill the ones there are, and says what it did and why in the activity log. A dry run only says what it
  would do. Servers the team connected itself are never removed (decision 0025).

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
    Then it prints "Nothing yet"
    And the cloud holds no servers of Weft's
