Feature: A failed server's apps start elsewhere
  When a server fails, every app placed on it starts at once on another of its team's servers that takes it and has
  room, where placement would put it (decision 0177). An app no server has room for with the memory it had runs with
  the 512 or 256 MB of an app that sets nothing, and its entry in the activity log says so (decision 0257). A server
  has failed when its agent has not called for half a minute and its router answers nothing from outside, on its own
  address. A server only cut off from the control plane, its router still answering, keeps its apps (decision 0074).
  Each app started again is told once in the activity log, and the entry that says the server went offline says what
  became of its apps: the failover writes it as it starts them, however soon the server calls again, and the server is
  told back once it does.

  Background:
    Given the control plane is running
    And I ran `weft projects create shop --repo acme/shop`
    And the repository acme/shop is an app that answers "hello"

  Scenario: A failed server's app starts on another of the team's servers
    Given srv_1 with 1024 MB runs shop's production
    And srv_2 with 1024 MB is connected
    When srv_1 fails
    And a minute passes
    And Weft looks for failed servers
    Then shop's production is served by srv_2
    And `weft activity` says once "started shop's production again on srv_2: srv_1 stopped answering"
    When Weft looks at its servers
    Then `weft activity` says once "srv_1 went offline and its router was not reached: any apps it ran were started again on the team's other servers"

  Scenario: A failed server's app runs with less memory where no server has room for all it had
    Given srv_1 with 4096 MB runs shop's production, with 2048 MB set aside for it
    And srv_2 with 700 MB is connected
    When srv_1 fails
    And a minute passes
    And Weft looks for failed servers
    Then shop's production is served by srv_2
    And `weft activity` says once "it has 512 MB there and not 2048 MB: no server has that much free. Deploy it again once one has"
    When I run `weft servers list`
    Then it prints "512/700 MB"

  Scenario: A failed server back within a minute is told offline, then back
    Given srv_1 with 1024 MB runs shop's production
    And srv_2 with 1024 MB is connected
    When a minute passes
    And srv_1 fails
    And 40 seconds pass, the other servers calling in
    And Weft looks for failed servers
    Then shop's production is served by srv_2
    And `weft activity` says once "srv_1 went offline and its router was not reached: any apps it ran were started again on the team's other servers"
    When srv_1 asks for work
    And Weft looks at its servers
    Then `weft activity` says once "srv_1 is back online after 40 s"

  Scenario: An app moving onto a server that fails starts on another, and its move stops
    Given srv_1 with 1024 MB runs shop's production
    And srv_2 with 2048 MB is connected
    And srv_3 with 1024 MB is connected
    When I run `weft servers drain srv_1`
    Then shop's production is served by srv_2
    When srv_2 fails
    And a minute passes
    And Weft looks for failed servers
    Then shop's production is served by srv_3
    And `weft activity` says once "stopped moving shop's production from srv_1 to srv_2"
    And `weft activity` says once "started shop's production again on srv_3: srv_2 stopped answering"

  Scenario: A server cut off from the control plane, its router still answering, keeps its apps
    Given srv_1 with 1024 MB runs shop's production
    And srv_2 with 1024 MB is connected
    When srv_1 can no longer reach the control plane
    And a minute passes
    And Weft looks for failed servers
    Then shop's production is still served by srv_1
    When Weft looks at its servers
    Then `weft activity` says once "srv_1 went offline: its apps keep serving as they were, and deploys to it wait until it is back"

  Scenario: A failed server's app with nowhere to go waits for a server, which the autoscaler adds
    Given srv_1 with 1024 MB runs shop's production
    And srv_2 with 1024 MB is connected
    And I ran `weft servers label srv_2 preview`
    And I ran `weft clouds connect hetzner --region fsn1 --max-servers 2` with the hetzner token "provider-token"
    When srv_1 fails
    And a minute passes
    And Weft looks for failed servers
    And Weft looks at its servers
    And the autoscaler looks at the pool
    And I run `weft activity`
    Then it prints "srv_1 went offline and its router was not reached: its apps stay on it until it is back, or until another of the team's servers takes them"
    And it prints "autoscaler: added srv_"
    And it prints "apps waiting for a server need 512 MB"
    When the server Weft made calls in with 1024 MB
    And Weft looks for failed servers
    And I run `weft activity`
    Then it prints "started shop's production again on srv_"
