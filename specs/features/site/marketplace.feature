@browser
Feature: weft.sh Marketplace landing page
  /marketplace is an index: what an app needs, and each app of the domain's catalog (held JSON) that answers it, a line
  each. What is true of every app on it is said once, and nothing on it asks for a click that leads nowhere.

  Scenario: The marketplace lists what there is for each need, and says once that none can be installed yet
    When a visitor opens "/marketplace"
    Then the marketplace shows every catalog app from the held JSON, under the need it answers
    And it says once that none can be installed yet, and gives none a button
    And Postgres is said to be first, with its backups in the visitor's own bucket

  Scenario: The whole list is read in a screen and a half
    When a visitor opens the marketplace catalog on a desktop
    Then each app takes a line of the list and not a screen of it
    When a visitor opens the marketplace catalog on a phone
    Then each app takes a few lines of the list and not a screen of it

  Scenario: Search narrows the list by name, need or what an app is for, without sideways scroll
    When a visitor opens the marketplace catalog on a desktop
    And they search the marketplace for "neon"
    Then only apps matching "neon" stay visible
    When they search the marketplace for "Cache & Queues"
    Then only Cache & Queues apps stay visible
    When they search the marketplace for "a thing nobody makes"
    Then no app stays visible, and the page says that nothing matches
    When they search the marketplace for ""
    Then every app is back
    And the marketplace fits without scrolling sideways at 1280, 768, 414, 390 and 375

  Scenario: Marketplace search works on a phone
    When a visitor opens the marketplace catalog on a phone
    And they search the marketplace for "svix"
    Then only apps matching "svix" stay visible
    And the marketplace fits without scrolling sideways
