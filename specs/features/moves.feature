Feature: Moving apps between servers
  An app moves whole to another of its team's servers that takes its kind and has room (decision 0071): when a
  person drains a server, and when the autoscaler drains one it made as load drops. The server it leaves holds the
  app's requests while it stops it, so the app never runs on two servers, then forwards them to the new one until
  every resolver has forgotten the old address: no request fails. With the team's bucket connected the new server
  takes the app's build from it; without one it builds the same commit again.

  Background:
    Given the control plane is running
    And I ran `weft projects create shop --repo acme/shop`
    And the repository acme/shop builds with "mkdir -p out && echo built > out/index.html" into "out"

  @pending
  Scenario: Draining a server moves its app to another, and no request fails
    Given srv_1 with 1024 MB runs shop's production
    And srv_2 with 1024 MB is connected
    And requests for shop keep arriving at srv_1
    When I run `weft servers drain srv_1`
    Then it prints "Moving shop from srv_1 to srv_2"
    And shop's production is served by srv_2
    And srv_1 stopped shop before srv_2 started it
    And no request for shop failed
    And `weft servers list` shows srv_1 as "draining", running nothing

  @pending
  Scenario: While an app moves, the servers list says so on both servers, and then what the one it left forwards
    Given srv_1 with 1024 MB runs shop's production
    And srv_2 with 1024 MB is connected
    And I ran `weft domains add shop example.com`
    When I run `weft servers drain srv_1`
    Then `weft servers list` says "moving shop from srv_1 to srv_2: srv_2 is getting its build" under srv_1 and srv_2
    When shop's move to srv_2 is over
    Then `weft servers list` says under srv_1 that it forwards example.com until its A record points at srv_2's address

  @pending
  Scenario: With the team's bucket connected, the app moves without a rebuild
    Given the team's bucket is connected
    And srv_1 with 1024 MB runs shop's production
    And srv_2 with 1024 MB is connected
    When I run `weft servers drain srv_1`
    Then shop's production is served by srv_2
    And srv_2 ran no build for shop

  @pending
  Scenario: Without a bucket, the new server builds the same commit again
    Given srv_1 with 1024 MB runs shop's production
    And srv_2 with 1024 MB is connected
    When I run `weft servers drain srv_1`
    Then shop's production is served by srv_2
    And srv_2 built the commit srv_1 had built

  @pending
  Scenario: A move whose build cannot be staged leaves the app where it was
    Given srv_1 with 1024 MB runs shop's production
    And srv_2 with 1024 MB is connected
    And the repository acme/shop can no longer be read
    When I run `weft servers drain srv_1`
    Then shop's production is still served by srv_1
    And `weft activity` says the move of shop to srv_2 stopped, and why

  @pending
  Scenario: A drain stops where an app fits nowhere, and says so
    Given srv_1 with 1024 MB runs shop's production
    When I run `weft servers drain srv_1`
    Then the command fails with exit code 6
    And it says "shop's production fits on no other server"
    And shop's production is still served by srv_1

  @pending
  Scenario: When load drops, apps move off the extra server and it is destroyed with no failed requests
    Given srv_1 with 4096 MB is connected
    And I ran `weft clouds connect hetzner --region fra1 --max-servers 2` with the hetzner token "provider-token"
    And a server Weft made runs shop's production
    And requests for shop keep arriving at the server Weft made
    When the autoscaler looks at the pool
    And 11 minutes pass
    And the autoscaler looks at the pool
    Then shop's production is served by srv_1
    And no request for shop failed
    And the cloud holds no servers of Weft's

  @pending
  Scenario: A production whose custom domain is an A record moves only by hand, which says which record to change
    Given srv_1 with 1024 MB runs shop's production
    And srv_2 with 1024 MB is connected
    And I ran `weft domains add shop example.com`
    When I run `weft servers drain srv_1`
    Then it prints "point example.com's A record at srv_2's address"
    And shop's production is served by srv_2
