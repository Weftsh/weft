Feature: Marketplace catalog, Self-Hosted Neon, and BYO-S3 backup
  A team browses curated marketplace templates. Everything in the catalog, Self-Hosted Neon too, is Coming soon until a
  server can run it, and cannot be provisioned before (decision 0214). Weft is open-code / source-available under
  FSL-1.1-ALv2.

  Background:
    Given the control plane is running
    And I ran `weft projects create shop --repo acme/shop`

  Scenario: Catalog lists Self-Hosted Neon and Svix as Coming Soon
    When I run `weft marketplace catalog`
    Then it prints "neon — Self-Hosted Neon"
    And it prints "coming_soon"
    And it prints "svix"
    And it does not print "available"

  Scenario: Coming Soon templates including Neon cannot be provisioned
    When I run `weft marketplace provision neon shop-db`
    Then it fails with "coming soon"
    When I run `weft marketplace provision svix hooks`
    Then it fails with "coming soon"
