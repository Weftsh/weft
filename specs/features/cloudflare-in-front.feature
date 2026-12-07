Feature: Cloudflare in front of a project's custom domains
  A project whose custom domains are proxied by Cloudflare turns on "Cloudflare in front" in one step. Its custom
  domains then answer Cloudflare's addresses alone, so Cloudflare's cache, firewall and limits cannot be walked
  around, and Cloudflare is believed about who each visitor is, so the project's own firewall, rate limit and access
  log see the visitor rather than Cloudflare. Weft's own names for the project stay as they are (decision 0102).

  Background:
    Given the control plane is running
    And I ran `weft projects create shop --repo acme/shop`
    And the repository acme/shop is an app that answers "Hello from the app"
    And a server is connected
    And I ran `weft deploy shop`
    And the server took its next job
    And I ran `weft domains add shop www.shop.example`

  Scenario: Only Cloudflare reaches a custom domain it is in front of
    When I run `weft firewall cloudflare shop on`
    Then it prints "Cloudflare is in front of shop's custom domains"
    When the server refreshes its routes
    Then a visitor from 203.0.113.7 gets status 403 from "www.shop.example/"
    And a visitor from 198.51.100.4 through Cloudflare at 104.16.0.1 gets "Hello from the app at /" from "www.shop.example/"
    And a visitor from 203.0.113.7 gets "Hello from the app at /" from "shop.weft.test/"

  Scenario: The project's firewall judges the visitor Cloudflare names
    Given I ran `weft firewall cloudflare shop on`
    And I ran `weft firewall block shop 203.0.113.0/24`
    And the server refreshes its routes
    Then a visitor from 203.0.113.7 through Cloudflare at 104.16.0.1 gets status 403 from "www.shop.example/"
    And a visitor from 198.51.100.4 through Cloudflare at 2606:4700::1 gets "Hello from the app at /" from "www.shop.example/"

  Scenario: Nobody but Cloudflare is believed about who the visitor is
    Given I ran `weft firewall cloudflare shop on`
    And I ran `weft firewall allow shop 198.51.100.0/24`
    And the server refreshes its routes
    Then a visitor from 198.51.100.4 through Cloudflare at 203.0.113.9 gets status 403 from "www.shop.example/"
    And a visitor from 198.51.100.4 through Cloudflare at 104.16.0.1 gets status 403 from "shop.weft.test/"

  Scenario: It is shown, and taken away again
    When I run `weft firewall cloudflare shop on`
    And I run `weft firewall show shop`
    Then it prints "Cloudflare is in front of its custom domains: they answer Cloudflare alone."
    When I run `weft firewall cloudflare shop off`
    Then it prints "shop's custom domains answer every address again."
    When the server refreshes its routes
    Then a visitor from 203.0.113.7 gets "Hello from the app at /" from "www.shop.example/"

  Scenario: A word other than on or off changes nothing
    When I run `weft firewall cloudflare shop orange`
    Then the command fails with exit code 3
    And it says "`orange` is not on or off"
    When I run `weft firewall show shop`
    Then it does not print "Cloudflare"
