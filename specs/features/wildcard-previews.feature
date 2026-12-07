Feature: A wildcard certificate for previews, proved through the control plane
  Where the control plane publishes Weft's names and is closed to sign-up, each server's router proves
  `*.<previews domain>` by DNS-01: it hands its value to the control plane through its agent, the control plane
  publishes it at `_acme-challenge.<previews domain>` beside the names it already publishes, and the authority checks
  it there (decision 0101). Every preview is then served with that one certificate from the moment its route reaches
  the server, with no certificate of its own to wait for. No DNS credential leaves the control plane.

  Background:
    Given the control plane is running
    And the control plane answers DNS for its domains
    And I ran `weft projects create shop --repo acme/shop`
    And the repository acme/shop builds with "mkdir -p dist && echo '<h1>Shop</h1>' > dist/index.html" into "dist"

  Scenario: Every preview is served with the one wildcard, from its first request
    Given a server that proves the previews wildcard is connected
    When I run `weft deploy shop --branch feature/cart`
    And the server takes its next job
    And the server's router asks for the certificates it needs
    Then the authority was asked for "*.preview.test" and nothing else
    And the authority found the router's value at "_acme-challenge.preview.test"
    And nothing is published at "_acme-challenge.preview.test" any more
    And "feature-cart--shop.preview.test" answers over HTTPS, asking who is opening it

  Scenario: A router the authority gives no wildcard gives each preview a certificate of its own
    Given a server that proves the previews wildcard is connected
    And the authority issues no more wildcards this week
    When I run `weft deploy shop --branch feature/cart`
    And the server takes its next job
    And the server's router asks for the certificates it needs
    Then the authority was asked for "feature-cart--shop.preview.test" and nothing else
    And "feature-cart--shop.preview.test" answers over HTTPS, asking who is opening it
    And nothing is published at "_acme-challenge.preview.test" any more

  Scenario: The control plane publishes a value only where the previews wildcard is proved
    Given a server that proves the previews wildcard is connected
    When the server's agent is asked to publish a value at "_acme-challenge.shop.weft.test"
    Then the control plane refuses, saying "_acme-challenge.shop.weft.test is not where the previews wildcard is proved"
    And nothing is published at "_acme-challenge.shop.weft.test"
