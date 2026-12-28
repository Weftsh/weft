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
