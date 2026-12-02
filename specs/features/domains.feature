Feature: Custom domains
  A project's production answers on any domain added to it, as well as its own URL. A domain belongs to
  one project at a time, and nobody can claim the platform's own domains or another project's.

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
