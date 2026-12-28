Feature: Every app's name resolves to the server that runs it
  An app's production name (`<project>-<scope>.…`) and each branch's preview name resolve to the server that
  runs them, with no DNS for anyone to set up: the control plane answers for Weft's domains itself
  (`WEFT_DNS_LISTEN`), or publishes the same names in Cloudflare, Route 53 or DigitalOcean Domains, and the
  operator points the domains' name servers at that place once. It answers for nothing else, never looks
  anything up for anyone, and publishes only addresses on the public internet (decision 0195).

  Background:
    Given the control plane is running
    And the control plane answers DNS for its domains
    And I ran `weft projects create shop --repo acme/shop`
    And the repository acme/shop builds with "mkdir -p out && echo built > out/index.html" into "out"
    And a server at 95.217.0.10 is connected

  Scenario: A deployed app's name and its branch's preview name resolve to its server
    When I run `weft deploy shop`
    And the server takes its next job
    Then "shop.weft.test" resolves to 95.217.0.10
    And "main--shop.preview.test" resolves to 95.217.0.10

  Scenario: An app whose production cannot be read keeps its name, and holds up no other team's
    Given another team's app blog is live on its server at 95.217.0.20
    And "blog.weft.test" resolves to 95.217.0.20
    And what its production serves can no longer be read
    When I run `weft deploy shop`
    And the server takes its next job
    Then "shop.weft.test" resolves to 95.217.0.10
    And "main--shop.preview.test" resolves to 95.217.0.10
    And "blog.weft.test" resolves to 95.217.0.20

  Scenario: A name nothing runs at does not exist
    Then "shop.weft.test" does not exist
    And "nothing.weft.test" does not exist

  Scenario: The control plane answers for no one else's names
    Then a question about "example.com" is refused
