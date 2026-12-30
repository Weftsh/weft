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
    When I run `weft marketplace provision neon shop-db --server srv_1`
    Then it fails with "coming soon"

  Scenario: A service says which server it runs on, and since when nothing is known of it while that is offline
    Given the service "shop-db" runs on "srv_db", whose agent last called at "1970-01-01 00:01 UTC"
    When I run `weft marketplace show shop-db`
    Then it prints "shop-db (neon) is running on srv_db."
    When 5 minutes pass
    And I run `weft marketplace show shop-db`
    Then it prints "is running on srv_db (offline: nothing is known of it since 1970-01-01 00:01 UTC)."
    When I run `weft marketplace list`
    Then it prints "running on srv_db (offline: nothing is known of it since 1970-01-01 00:01 UTC)"

  Scenario: A service that is stopped says why
    Given "srv_db" stopped the service "shop-db", as "it was filling its server's disk. Its data is kept."
    When I run `weft marketplace show shop-db`
    Then it prints "shop-db (neon) is stopped on srv_db"
    And it prints "it was filling its server's disk. Its data is kept."
