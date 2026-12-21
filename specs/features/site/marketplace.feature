@browser
Feature: weft.sh Marketplace landing page
  /marketplace renders every app from the domain catalog (held JSON), with search and category filter.
  Weft is open-code / source-available (FSL-1.1-ALv2); examples never use live customer IPs or domains.

  Scenario: The marketplace lists every catalog app with status and category
    When a visitor opens "/marketplace"
    Then the marketplace shows every catalog app from the held JSON
    And each listed app shows its category badge and availability status
    And Self-Hosted Neon is Coming soon with BYO-S3 backup highlight and no provision command

  Scenario: Search and category filter narrow the catalog without sideways scroll
    When a visitor opens the marketplace catalog on a desktop
    And they search the marketplace for "neon"
    Then only apps matching "neon" stay visible
    When they clear the marketplace search and choose category "Cache & Queues"
    Then only Cache & Queues apps stay visible
    And the marketplace fits without scrolling sideways at 1280, 768, 414, 390 and 375

  Scenario: Marketplace search works on a phone
    When a visitor opens the marketplace catalog on a phone
    And they search the marketplace for "svix"
    Then only apps matching "svix" stay visible
    And the marketplace fits without scrolling sideways
