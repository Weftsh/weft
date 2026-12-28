Feature: A server is added for an app that has grown out of every server, and none for one it could not hold
  An app that fits on none of a team's servers waits for one, and Weft adds it in the cloud account the team connected
  (`autoscaling.feature`). It adds none for an app whose own memory is more than one of the size it makes there has: the
  app would wait beside that one too, and beside the next, up to the account's limit. Told to take less, the app gets its
  server. An app that runs and is set to more than any server has left gets one as well, and moves there
  (`moves-for-memory.feature`), unless something else than room keeps it where it is. A server Weft made that is being
  drained is kept where it is the only one that could hold an app that waits.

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

  Scenario: An app set to more than any server has left gets a new server, moves there, and answers all along
    Given the repository acme/shop is an app that answers "hello"
    And srv_1 with 1024 MB runs shop's production
    And I ran `weft clouds connect hetzner --region fsn1 --max-servers 3` with the hetzner token "provider-token"
    And requests for shop keep arriving at srv_1
    And shop's production is set to 2048 MB
    And the repository acme/shop changes to answer "something newer"
    When I run `weft deploy shop`
    And Weft takes its moves a step
    And the autoscaler looks at the pool
    And I run `weft activity`
    Then it prints "autoscaler: added srv_"
    And it prints "apps waiting for a server need 2048 MB"
    And shop's production is still served by srv_1
    Given the server Weft made with 3900 MB is connected
    When Weft takes its moves a step
    Then every request for shop was answered, "hello at /" and then "something newer at /"
    And `weft servers list` shows 1 app on the server Weft made
    And `weft servers list` shows srv_1 as "online", running nothing
    And the cloud holds 1 server of Weft's

  Scenario: No server is added for a production that its custom domain holds on its server, until the domain is gone
    Given the repository acme/shop is an app that answers "hello"
    And srv_1 with 1024 MB runs shop's production
    And I ran `weft clouds connect hetzner --region fsn1 --max-servers 3` with the hetzner token "provider-token"
    # An A record: only its owner can point it at another server.
    And I ran `weft domains add shop example.com`
    And shop's production is set to 2048 MB
    When I run `weft deploy shop`
    And Weft takes its moves a step
    And the autoscaler looks at the pool
    Then the cloud holds no servers of Weft's
    And shop's production is still served by srv_1
    Given I ran `weft domains remove shop example.com`
    When Weft takes its moves a step
    And the autoscaler looks at the pool
    Then the cloud holds 1 server of Weft's

  Scenario: Once the move to the new server is cancelled, that deploy gets no second one
    Given the repository acme/shop is an app that answers "hello"
    And srv_1 with 1024 MB runs shop's production
    And I ran `weft clouds connect hetzner --region fsn1 --max-servers 3` with the hetzner token "provider-token"
    And shop's production is set to 2048 MB
    When I run `weft deploy shop`
    And Weft takes its moves a step
    And the autoscaler looks at the pool
    Then the cloud holds 1 server of Weft's
    Given the server Weft made with 3900 MB calls in, its agent one that takes an app's memory
    When Weft takes its moves a step
    And I run `weft activity`
    Then it prints "moving shop's production from srv_1 to srv_"
    # The new server calls in no more. The time is past the autoscaler's wait between two servers.
    When 6 minutes pass for Weft and its servers
    And Weft takes its moves a step
    And I run `weft activity`
    Then it prints "stopped moving shop's production to srv_"
    When the autoscaler looks at the pool
    Then the cloud holds 1 server of Weft's
    And shop's production is still served by srv_1

  Scenario: A server Weft made that is being drained is kept for an app that only it could hold
    Given a server with 1024 MB is connected
    And the server took its next job
    And I ran `weft clouds connect hetzner --region fsn1 --max-servers 3 --size cx32` with the hetzner token "provider-token"
    And I ran `weft servers create hetzner`
    And the server Weft made with 16384 MB calls in, its agent one that takes an app's memory
    And the server Weft made runs blog too
    # The servers Weft makes there from now on have 4096 MB.
    And I ran `weft clouds connect hetzner --region fsn1 --max-servers 3 --size cx22` with the hetzner token "provider-token"
    When the autoscaler looks at the pool
    Then `weft servers list` shows the new server as "draining"
    Given shop's production is set to 8192 MB
    And I ran `weft deploy shop`
    And the server Weft made with 16384 MB calls in, its agent one that takes an app's memory
    When the autoscaler looks at the pool
    And I run `weft activity`
    Then it prints ", which was being removed"
    And it prints "apps waiting for a server need 8192 MB"
    And it does not print "autoscaler: added srv_"
    And the cloud holds 1 server of Weft's
    When the server Weft made, whose agent takes an app's memory, asks for work
    Then it is given the build of shop
    And `weft servers list` shows 2 apps on the server Weft made

  Scenario: An app whose deploy waits for memory is not moved to even servers out, and the hold at the limit is said and mailed
    Given the control plane is running and sends mail
    And ops@example.com confirmed Weft's alerts
    And I ran `weft clouds connect hetzner --region fsn1 --max-servers 1` with the hetzner token "provider-token"
    And I ran `weft servers create hetzner`
    And the server Weft made with 3900 MB calls in, its agent one that takes an app's memory
    And I ran `weft projects create shop --repo acme/shop`
    And shop's production is set to 2048 MB
    And the server Weft made, whose agent takes an app's memory, runs shop
    And the server Weft made, whose agent takes an app's memory, runs api
    And srv_2 with 1024 MB calls in, its agent one that takes an app's memory
    # No server can give it that. It has 512 MB, which srv_2 has free.
    And api's production is set to 3000 MB
    When I run `weft deploy api`
    And Weft takes its moves a step
    And the autoscaler looks at the pool
    And I run `weft activity`
    Then it prints "autoscaler: held at the limit of 1 server in hetzner"
    And it prints "apps waiting for a server need 3000 MB"
    And the reason has the same sentences
    And it does not print "moving api's production"
    When I run `weft deployments list api`
    Then it prints "api needs 3000 MB, and "
    When I run `weft clouds list`
    Then under it, indented, it says why apps stay, where <made> is the server Weft made:
      """
      srv_2 has 100% of its memory free, and nothing can move there.
      api's production stays on <made>, because its next deploy waits for more memory than <made> has for it.
      """
    When Weft sends its alerts
    Then ops@example.com was mailed once "Weft: held at the limit of 1 server in hetzner"
    # Its deploy fits where it is now, and holds the app there no more.
    Given api's production is set to 512 MB
    When the autoscaler looks at the pool
    And I run `weft activity`
    Then it prints "autoscaler: moving api's production from "
