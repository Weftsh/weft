Feature: No server is added for an app that a new server could not hold
  An app that fits on none of a team's servers waits for one, and Weft adds it in the cloud account the team connected
  (`autoscaling.feature`). It adds none for an app whose own memory is more than one of the size it makes there has: the
  app would wait beside that one too, and beside the next, up to the account's limit. Told to take less, the app gets its
  server.

  Background:
    Given the control plane is running
    And I ran `weft projects create shop --repo acme/shop`
    And the repository acme/shop builds with "mkdir -p out && echo built > out/index.html" into "out"

  Scenario: An app larger than the servers Weft makes gets none, and one that fits on them does
    Given a server with 1024 MB is connected
    And the server took its next job
    # The servers of the size Weft picks there have 4096 MB.
    And I ran `weft clouds connect hetzner --region fsn1 --max-servers 3` with the hetzner token "provider-token"
    And shop's production is set to 8192 MB
    And I ran `weft deploy shop`
    When the autoscaler looks at the pool
    And the autoscaler looks at the pool
    And I run `weft activity`
    Then it does not print "autoscaler:"
    And the cloud holds no servers of Weft's
    And `weft deployments list shop` says "8192 MB free (the most free is 1024 MB)"
    Given shop's production is set to 2048 MB
    And I ran `weft deploy shop`
    When the autoscaler looks at the pool
    And I run `weft activity`
    Then it prints "autoscaler: added srv_"
    And it prints "apps waiting for a server need 2048 MB"
    And the cloud holds 1 server of Weft's

  Scenario: A new app larger than the servers Weft makes says so, with their size, wherever its deploy waits
    Given a server with 1024 MB is connected
    And the server took its next job
    And I ran `weft clouds connect hetzner --region fsn1 --max-servers 3` with the hetzner token "provider-token"
    And shop's production is set to 8192 MB
    # No server of that size has said what it has, so the dry run goes by what the provider lists, and a list asks nobody.
    When I run `weft deploy shop --dry-run`
    Then it prints "shop needs 8192 MB, and the servers Weft makes in this account have about 3584 MB: lower its memory, or pick a larger size"
    Given I ran `weft deploy shop`
    Then `weft deployments list shop` says "8192 MB free (the most free is 1024 MB)"
    Given I ran `weft servers create hetzner`
    And the server Weft made with 3900 MB calls in, its agent one that takes an app's memory
    Then `weft deployments list shop` says "shop needs 8192 MB, and the servers Weft makes in this account have 3900 MB: lower its memory, or pick a larger size"
    When I run `weft deploy shop --dry-run`
    Then it prints "shop needs 8192 MB, and the servers Weft makes in this account have 3900 MB: lower its memory, or pick a larger size"

  Scenario: So does an app that runs, whose next deploy needs more than those servers have
    Given the repository acme/shop is an app that answers "hello"
    And srv_1 with 1024 MB runs shop's production
    And I ran `weft clouds connect hetzner --region fsn1 --max-servers 3` with the hetzner token "provider-token"
    And I ran `weft servers create hetzner`
    And the server Weft made with 3900 MB calls in, its agent one that takes an app's memory
    And shop's production is set to 8192 MB
    When I run `weft deploy shop --dry-run`
    Then it prints "shop needs 8192 MB, and the servers Weft makes in this account have 3900 MB: lower its memory, or pick a larger size"
    Given I ran `weft deploy shop`
    Then `weft deployments list shop` says "shop needs 8192 MB, and the servers Weft makes in this account have 3900 MB: lower its memory, or pick a larger size"
    And shop's production is still served by srv_1
