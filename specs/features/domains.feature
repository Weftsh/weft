Feature: Custom domains
  A project's production answers on any domain added to it, as well as its own URL. A domain belongs to
  one project at a time, and nobody can claim the platform's own domains or another project's. Adding one
  says the one DNS record to make for it, at the provider of its zone (decision 0064): a CNAME to production's
  own name, which Weft keeps pointed at whichever server runs it, or, at a zone's apex or where Weft publishes
  no names, an A record to the server production runs on.

  Background:
    Given the control plane is running
    And I ran `weft projects create shop --repo acme/shop`

  Scenario: Production answers on an added domain
    Given the repository acme/shop builds with "mkdir -p dist && echo '<h1>Shop</h1>' > dist/index.html" into "dist"
    And a server is connected
    And I ran `weft domains add shop www.shop.example`
    When I run `weft deploy shop`
    And the server takes its next job
    Then the router on that server answers "www.shop.example/" with "<h1>Shop</h1>"
    And `weft domains list shop` shows "www.shop.example"

  Scenario: A domain belongs to one project
    Given I ran `weft projects create blog --repo acme/blog`
    And I ran `weft domains add shop www.shop.example`
    When I run `weft domains add blog WWW.Shop.Example`
    Then the command fails with exit code 6 saying "www.shop.example already belongs to shop"

  Scenario: The platform's own domains cannot be claimed
    When I run `weft domains add shop blog.weft.test`
    Then the command fails with exit code 3 saying "the platform's own"
    When I run `weft domains add shop main--blog.preview.test`
    Then the command fails with exit code 3 saying "the platform's own"

  Scenario: A removed domain stops answering
    Given the repository acme/shop builds with "mkdir -p dist && echo '<h1>Shop</h1>' > dist/index.html" into "dist"
    And a server is connected
    And I ran `weft domains add shop www.shop.example`
    And I ran `weft deploy shop`
    And the server took its next job
    When I run `weft domains remove shop www.shop.example`
    And the server takes its next job
    Then the router on that server does not answer "www.shop.example/"

  Scenario: A domain under its zone is pointed at production's own name, which follows production
    Given the control plane answers DNS for its domains
    When I run `weft domains add shop www.shop.example`
    Then it prints "Make this record at the DNS provider for shop.example:"
    And it says to make the record "CNAME www shop.weft.test"
    And `weft domains list shop` shows the record "CNAME www shop.weft.test" for "www.shop.example"

  Scenario: A zone's own name is pointed at the server production runs on, by its address
    Given the control plane answers DNS for its domains
    And the repository acme/shop builds with "mkdir -p dist && echo '<h1>Shop</h1>' > dist/index.html" into "dist"
    And a server at 95.217.0.10 is connected
    And I ran `weft deploy shop`
    And the server took its next job
    When I run `weft domains add shop shop.co.uk`
    Then it prints "Make this record at the DNS provider for shop.co.uk:"
    And it says to make the record "A @ 95.217.0.10"

  Scenario: Where Weft publishes no names, a domain is pointed at production's server by its address
    Given the repository acme/shop builds with "mkdir -p dist && echo '<h1>Shop</h1>' > dist/index.html" into "dist"
    And a server at 95.217.0.10 is connected
    And I ran `weft deploy shop`
    And the server took its next job
    When I run `weft domains add shop www.shop.example`
    Then it says to make the record "A www 95.217.0.10"
    And `weft domains list shop` shows the record "A www 95.217.0.10" for "www.shop.example"

  Scenario: A domain that needs an address says so until production runs somewhere
    When I run `weft domains add shop shop.example`
    Then it prints "shop runs on no server yet, so there is no address to point shop.example at"
    And `weft domains list shop` shows the record "- - once shop runs on a server" for "shop.example"
