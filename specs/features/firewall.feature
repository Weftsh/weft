Feature: Each project's firewall
  A project can refuse addresses, let in only the ones it names, and hold each address to a rate limit. The
  router on each server decides before anything else (the preview's sign-in, the build's routes, a wake), from
  the connection's address and never from a header a visitor writes; behind a proxy its server names, from the
  address the proxy forwards (decision 0056).

  Background:
    Given the control plane is running
    And I ran `weft projects create shop --repo acme/shop`
    And the repository acme/shop is an app that answers "Hello from the app"
    And a server is connected
    And I ran `weft deploy shop`
    And the server took its next job

  @pending
  Scenario: A blocked range is refused, and everyone else gets through
    When I run `weft firewall block shop 203.0.113.0/24`
    Then it prints "Blocked 203.0.113.0/24 from shop."
    When the server refreshes its routes
    Then a visitor from 203.0.113.7 gets status 403 from "shop.weft.test/"
    And a visitor from 198.51.100.4 gets "Hello from the app at /" from "shop.weft.test/"

  @pending
  Scenario: Letting one range in shuts out everyone else, and a block inside it still wins
    Given I ran `weft firewall allow shop 198.51.100.0/24`
    And I ran `weft firewall block shop 198.51.100.66`
    And the server refreshes its routes
    Then a visitor from 198.51.100.4 gets "Hello from the app at /" from "shop.weft.test/"
    And a visitor from 198.51.100.66 gets status 403 from "shop.weft.test/"
    And a visitor from 203.0.113.7 gets status 403 from "shop.weft.test/"

  @pending
  Scenario: A rate limit holds each address to its share, and leaves the others alone
    Given I ran `weft firewall limit shop 3 --per 60`
    And the server refreshes its routes
    When a visitor from 203.0.113.7 opens "shop.weft.test/" 3 times
    Then a visitor from 203.0.113.7 gets status 429 from "shop.weft.test/", told to try again in 20 seconds
    And a visitor from 198.51.100.4 gets "Hello from the app at /" from "shop.weft.test/"
    When 20 seconds pass
    Then a visitor from 203.0.113.7 gets "Hello from the app at /" from "shop.weft.test/"

  @pending
  Scenario: A visitor cannot name their own address
    Given I ran `weft firewall allow shop 198.51.100.0/24`
    And the server refreshes its routes
    Then a visitor from 203.0.113.7 saying it is for 198.51.100.4 gets status 403 from "shop.weft.test/"

  @pending
  Scenario: Behind a proxy the server trusts, the visitor is the address the proxy forwards
    Given the server's router trusts the proxies at 10.0.0.0/8
    And I ran `weft firewall block shop 203.0.113.7`
    And the server refreshes its routes
    Then a visitor from 203.0.113.7 through the proxy at 10.0.0.2 gets status 403 from "shop.weft.test/"
    And a visitor from 198.51.100.4 through the proxy at 10.0.0.2 gets "Hello from the app at /" from "shop.weft.test/"

  Scenario: The firewall is shown, and each rule taken away again
    Given I ran `weft firewall block shop 203.0.113.7`
    And I ran `weft firewall allow shop 198.51.100.0/24`
    And I ran `weft firewall limit shop 100 --per 60`
    When I run `weft firewall show shop`
    Then it prints "block  203.0.113.7"
    And it prints "allow  198.51.100.0/24"
    And it prints "Every other address is refused."
    And it prints "Each address may send 100 requests in 60 seconds."
    When I run `weft firewall remove shop 198.51.100.0/24`
    And I run `weft firewall limit shop off`
    And I run `weft firewall show shop`
    Then it does not print "198.51.100.0/24"
    And it does not print "Every other address is refused."
    And it prints "No rate limit."

  Scenario: A range written with an address inside it is kept as its network
    When I run `weft firewall block shop 198.51.100.7/24`
    Then it prints "Blocked 198.51.100.0/24 from shop."

  Scenario: What the firewall cannot read changes nothing
    When I run `weft firewall block shop 203.0.113.7/33`
    Then the command fails with exit code 3
    And it says "`203.0.113.7/33` has a prefix longer than its address: at most /32 for IPv4 and /128 for IPv6"
    When I run `weft firewall limit shop 0 --per 60`
    Then the command fails with exit code 3
    And it says "a rate limit is 1 to 1000000 requests in 1 to 86400 seconds"
    When I run `weft firewall show shop`
    Then it prints "No rules: every address is let in."

  Scenario: An agent token held to previews cannot change the firewall, and each change is written down
    Given I made an agent token "claude" with `weft tokens create --name claude --project shop`
    When the agent runs `weft firewall block shop 203.0.113.7`
    Then the command fails with exit code 4
    When I run `weft firewall block shop 203.0.113.7`
    And I run `weft activity`
    Then it prints "the operator's token: firewall.block /v1/projects/shop/firewall/block"
