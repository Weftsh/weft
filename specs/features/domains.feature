Feature: Custom domains
  A project's production answers on any domain added to it, as well as its own URL. A domain belongs to
  one project at a time, and nobody can claim the platform's own domains or another project's. Adding one
  says the one DNS record to make for it, at the provider of its zone (decision 0064): a CNAME to production's
  own name, which Weft keeps pointed at whichever server runs it, or, at a zone's apex or where Weft publishes
  no names, an A record to the server production runs on. Each domain then says where it stands, checked from
  outside as a visitor's browser finds it (decision 0098): no record yet, pointed somewhere else (named, Vercel
  by its own names), waiting for its certificate, live, live over HTTP under a name no authority issues
  certificates for, or through Cloudflare, which Weft cannot see past (decision 0102). A domain another team's
  project holds moves to the team that proves in DNS that it is its own, with a TXT record no other team's record
  stands in for (decision 0182).

  Background:
    Given the control plane is running with GitHub sign-in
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

  Scenario: A domain another team holds moves to the team that proves in DNS it is its own
    Given octocat is a member of another team
    And octocat ran `weft login` and signed in with GitHub in the browser
    And `weft projects create theirs --repo other/theirs` with their saved token succeeds
    And `weft domains add theirs www.shop.example` with their saved token succeeds
    When I run `weft domains add shop www.shop.example`
    Then the command fails with exit code 6 saying "www.shop.example belongs to a project of another team"
    And the command fails with exit code 6 saying "make the record TXT _weft.www weft-verify="
    And the command fails with exit code 6 saying "at the DNS provider for shop.example, then add it again"
    When DNS holds the TXT record it said to make
    And I run `weft domains add shop www.shop.example`
    Then `weft domains list shop` shows "www.shop.example"
    And `weft domains list theirs` with their saved token does not say "www.shop.example"
    And `weft activity` with their saved token says "moved www.shop.example from theirs to a project of another team"
    And `weft domains add theirs www.shop.example` with their saved token fails with exit code 6

  Scenario: A domain another team holds stays where it is while DNS gives no answer
    Given octocat is a member of another team
    And octocat ran `weft login` and signed in with GitHub in the browser
    And `weft projects create theirs --repo other/theirs` with their saved token succeeds
    And `weft domains add theirs www.shop.example` with their saved token succeeds
    And DNS gives no answer for "_weft.www.shop.example": "the resolver did not answer within 2 seconds"
    When I run `weft domains add shop www.shop.example`
    Then the command fails with exit code 7 saying "the resolver did not answer within 2 seconds"
    And `weft domains list theirs` with their saved token says "www.shop.example"

  Scenario: The platform's own domains cannot be claimed
    When I run `weft domains add shop blog.weft.test`
    Then the command fails with exit code 3 saying "the platform's own"
    When I run `weft domains add shop main--blog.preview.test`
    Then the command fails with exit code 3 saying "the platform's own"

  Scenario: A project has a hundred domains at most
    Given shop has 99 custom domains
    And I ran `weft domains add shop www.shop.example`
    When I run `weft domains add shop one-more.shop.example`
    Then the command fails with exit code 6 saying "shop has 100 domains, the most a project may have: remove one it no longer needs first"
    When I run `weft domains remove shop www.shop.example`
    And I run `weft domains add shop one-more.shop.example`
    Then `weft domains list shop` shows "one-more.shop.example"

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

  Scenario: A domain with no record yet says to make the one shown
    Given the control plane answers DNS for its domains
    When I run `weft domains add shop www.shop.com`
    Then it prints "DNS has no record for it yet: make the record shown."
    And `weft domains list shop` shows "waiting" for "www.shop.com"

  Scenario: A domain still at Vercel says so, and what to change it to
    Given the control plane answers DNS for its domains
    And DNS points "www.shop.com" at "cname.vercel-dns.com"
    When I run `weft domains add shop www.shop.com`
    Then it prints "It points at Vercel (cname.vercel-dns.com): change it to the record shown."
    And `weft domains list shop` shows "elsewhere" for "www.shop.com"

  Scenario: A domain pointed at production waits for its certificate, then is live
    Given the control plane answers DNS for its domains
    And the repository acme/shop builds with "mkdir -p dist && echo '<h1>Shop</h1>' > dist/index.html" into "dist"
    And a server at 95.217.0.10 is connected
    And I ran `weft deploy shop`
    And the server took its next job
    And I ran `weft domains add shop www.shop.com`
    When DNS points "www.shop.com" at "shop.weft.test"
    And 30 seconds pass
    Then `weft domains list shop` shows "certificate" for "www.shop.com"
    When HTTPS at 95.217.0.10 answers with a certificate for "www.shop.com"
    And 30 seconds pass
    Then `weft domains list shop` shows "live" for "www.shop.com"

  Scenario: A domain no authority issues certificates for is live over HTTP once it points at production
    Given the control plane answers DNS for its domains
    And the repository acme/shop builds with "mkdir -p dist && echo '<h1>Shop</h1>' > dist/index.html" into "dist"
    And a server at 95.217.0.10 is connected
    And I ran `weft deploy shop`
    And the server took its next job
    And DNS points "www.shop.example" at "shop.weft.test"
    When I run `weft domains add shop www.shop.example`
    Then `weft domains list shop` shows "http" for "www.shop.example"

  Scenario: A domain that stops pointing at production is off the project's address after the next look
    Given the control plane answers DNS for its domains
    And the repository acme/shop builds with "mkdir -p dist && echo '<h1>Shop</h1>' > dist/index.html" into "dist"
    And a server at 95.217.0.10 is connected
    And I ran `weft deploy shop`
    And the server took its next job
    And DNS points "www.shop.example" at "shop.weft.test"
    When I run `weft domains add shop www.shop.example`
    Then `weft projects list --json` shows "https://www.shop.example"
    When DNS points "www.shop.example" at 198.51.100.7
    And 20 seconds pass and the projects are listed once
    Then `weft projects list --json` shows "https://shop.weft.test"
    And `weft projects list` does not show "https://www.shop.example"

  Scenario: A domain Cloudflare proxies says it is through Cloudflare, and whether production serves its certificate
    Given the control plane answers DNS for its domains
    And the repository acme/shop builds with "mkdir -p dist && echo '<h1>Shop</h1>' > dist/index.html" into "dist"
    And a server at 95.217.0.10 is connected
    And I ran `weft deploy shop`
    And the server took its next job
    And I ran `weft domains add shop www.shop.com`
    When DNS points "www.shop.com" at 104.21.48.1
    And 30 seconds pass
    Then `weft domains list shop` shows "cloudflare" for "www.shop.com"
    And it prints "production serves no certificate for it yet (nothing answered HTTPS at 95.217.0.10)"
    And no HTTPS check was made at 104.21.48.1
    When HTTPS at 95.217.0.10 answers with a certificate for "www.shop.com"
    And 30 seconds pass
    Then `weft domains list shop` shows "cloudflare" for "www.shop.com"
    And it prints "production serves a valid certificate for it, as Cloudflare's Full (strict) mode needs."

  Scenario: A domain DNS gives no answer for says it was not checked, and why
    Given DNS gives no answer for "www.shop.com": "the resolver did not answer within 2 seconds"
    When I run `weft domains add shop www.shop.com`
    Then it prints "Not checked: DNS did not answer (the resolver did not answer within 2 seconds)."

  Scenario: The check never connects to an address a domain's owner chose
    Given the repository acme/shop builds with "mkdir -p dist && echo '<h1>Shop</h1>' > dist/index.html" into "dist"
    And a server at 95.217.0.10 is connected
    And I ran `weft deploy shop`
    And the server took its next job
    And DNS points "www.shop.com" at 10.0.0.7
    When I run `weft domains add shop www.shop.com`
    Then `weft domains list shop` shows "elsewhere" for "www.shop.com"
    And no HTTPS check was made at 10.0.0.7

  Scenario: An agent reads where each domain stands as JSON
    Given the control plane answers DNS for its domains
    And DNS points "www.shop.com" at "cname.vercel-dns.com"
    And I ran `weft domains add shop www.shop.com`
    When I run `weft domains list shop --json`
    Then the JSON has "status" "elsewhere" and "status_detail" "Vercel (cname.vercel-dns.com)" for "www.shop.com"
