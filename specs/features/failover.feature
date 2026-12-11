Feature: A failed server's apps start elsewhere
  When a server fails, every app placed on it starts at once on another of its team's servers that takes it and has
  room, where placement would put it (decision 0177). A server has failed when its agent has not called for half a
  minute and its router answers nothing from outside, on its own address. A server only cut off from the control
  plane, its router still answering, keeps its apps (decision 0074). Each app started again is told once in the
  activity log.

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

  Scenario: A server cut off from the control plane, its router still answering, keeps its apps
    Given srv_1 with 1024 MB runs shop's production
    And srv_2 with 1024 MB is connected
    When srv_1 can no longer reach the control plane
    And a minute passes
    And Weft looks for failed servers
    Then shop's production is still served by srv_1

  Scenario: A failed server's app with nowhere to go waits for a server, which the autoscaler adds
    Given srv_1 with 1024 MB runs shop's production
    And srv_2 with 1024 MB is connected
    And I ran `weft servers label srv_2 preview`
    And I ran `weft clouds connect hetzner --region fsn1 --max-servers 2` with the hetzner token "provider-token"
    When srv_1 fails
    And a minute passes
    And Weft looks for failed servers
    And the autoscaler looks at the pool
    And I run `weft activity`
    Then it prints "autoscaler: added srv_"
    And it prints "apps waiting for a server need 512 MB"
    When the server Weft made calls in with 1024 MB
    And Weft looks for failed servers
    And I run `weft activity`
    Then it prints "started shop's production again on srv_"
