@browser
Feature: weft.sh Marketplace landing page
  /marketplace is an index: what an app needs, and each app of the domain's catalog (held JSON) that answers it, a line
  each. What is true of every app on it is said once, and nothing on it asks for a click that leads nowhere. An app has a
  /marketplace/<id> page of its own only once there is something true and particular to say of it: it can be installed,
  or more is decided of it than its line in the list.

  Scenario: The marketplace lists what there is for each need, and says once that none can be installed yet
    When a visitor opens "/marketplace"
    Then the marketplace shows every catalog app from the held JSON, under the need it answers
    And it says once that none can be installed yet, and gives none a button
    And Postgres is said to be first, with its backups in the visitor's own bucket
    And only an app with a page of its own links to one, and llms.txt and the sitemap name the same pages

  Scenario: The whole list is read in a screen and a half
    When a visitor opens the marketplace catalog on a desktop
    Then each app takes a line of the list and not a screen of it
    When a visitor opens the marketplace catalog on a phone
    Then each app takes a few lines of the list and not a screen of it

  Scenario: The list fits without sideways scroll
    When a visitor opens the marketplace catalog on a desktop
    Then the marketplace fits without scrolling sideways at 1280, 768, 414, 390 and 375

  Scenario: An app that is still coming says so on its own page, and what works today
    When a visitor opens "/marketplace/neon"
    Then the page says "it cannot be installed yet"
    And the page says "weft env set shop DATABASE_URL"
    And no app that is still coming gives a command to install it
