Feature: HTTPS, with certificates issued on the server
  The router on each server serves HTTPS for the hosts whose builds it has, with certificates it gets itself
  from an ACME authority (Let's Encrypt) by answering its HTTP-01 challenges on port 80, and sends plain HTTP
  to HTTPS once a host has one (decision 0018). No certificate, key or DNS credential leaves the server. Every answer
  over HTTPS tells the browser to come back to that name over HTTPS alone, as Vercel does, unless the deploy says
  otherwise (decision 0183).

  Background:
    Given the control plane is running
    And I ran `weft projects create shop --repo acme/shop`
    And the repository acme/shop builds with "mkdir -p dist && echo '<h1>Shop</h1>' > dist/index.html" into "dist"
    And a server that serves HTTPS is connected
    And I ran `weft domains add shop shop.example.com`
    And I ran `weft deploy shop`
    And the server took its next job

  Scenario: A custom domain is served over HTTPS once the server has its certificate
    When the server's router asks for the certificates it needs
    Then "shop.example.com" answers over HTTPS with "<h1>Shop</h1>"
    And plain HTTP to "shop.example.com/cart?item=7" is sent to "https://shop.example.com/cart?item=7"

  Scenario: Only names a public authority would issue for are asked for
    When the server's router asks for the certificates it needs
    Then the authority was asked for "shop.example.com" and nothing else

  Scenario: A browser that had a custom domain over HTTPS is told to use HTTPS alone there
    When the server's router asks for the certificates it needs
    Then "shop.example.com" answers over HTTPS telling the browser to use HTTPS alone there for two years
    And plain HTTP to "shop.example.com/cart" tells the browser nothing of the kind

  Scenario: A new project's first deploy opens over HTTPS although the server's own resolver does not know its name yet
    Given a control plane that names apps under "weft.example.com" is running
    And the control plane answers DNS for its domains
    And a server at 95.217.0.10 is connected, whose own resolver finds no app's name
    And I ran `weft projects create shop --repo acme/shop`
    When I run `weft deploy shop`
    And the server takes its next job
    And the server hears that Weft has published "shop.weft.example.com"
    And the server's router asks for the certificates it needs
    Then "shop.weft.example.com" answers over HTTPS with "<h1>Shop</h1>"

  Scenario: An app that failover started here opens over HTTPS as soon as the edge address leads here
    Given the team's edge address still leads to the server shop ran on, which stopped
    When the server's router asks for the certificates it needs
    Then "shop.example.com" has no certificate yet
    When the edge address moves to this server
    And 10 seconds later the server's router looks at its certificates again
    Then "shop.example.com" answers over HTTPS with "<h1>Shop</h1>"
