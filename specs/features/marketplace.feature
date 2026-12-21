Feature: Marketplace catalog, Self-Hosted Neon, and BYO-S3 backup
  A team browses curated marketplace templates, provisions Self-Hosted Neon, links it to a project so
  DATABASE_URL is injected automatically, configures BYO-S3 backup credentials, and starts a backup
  (decision 0214). Coming Soon templates cannot be provisioned. Weft is open-code / source-available
  under FSL-1.1-ALv2.

  Background:
    Given the control plane is running
    And I ran `weft projects create shop --repo acme/shop`

  Scenario: Catalog lists Self-Hosted Neon as Available and Svix as Coming Soon
    When I run `weft marketplace catalog`
    Then it prints "neon — Self-Hosted Neon"
    And it prints "available"
    And it prints "svix"
    And it prints "coming_soon"

  Scenario: Provisioning Neon, linking a project, and configuring BYO-S3 backup
    When I run `weft marketplace provision neon shop-db`
    Then it prints "Provisioned shop-db from neon"
    When I run `weft marketplace link shop-db shop`
    Then it prints "shop-db (neon)"
    And it prints "Projects: shop"
    When I run `weft marketplace backup-config shop-db https://s3.example.com us-east-1 backups AKIAEXAMPLE secretvalue`
    Then it prints "Configured BYO-S3 backup for shop-db"
    When I run `weft marketplace backup shop-db`
    Then it prints "Started backup"
    And it prints "pending"
    When I run `weft marketplace show shop-db`
    Then it prints "BYO-S3 backup: configured"

  Scenario: Coming Soon templates cannot be provisioned
    When I run `weft marketplace provision svix hooks`
    Then it fails with "coming soon"
