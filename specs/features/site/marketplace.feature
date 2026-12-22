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

  Scenario: The list fits without sideways scroll
    When a visitor opens the marketplace catalog on a desktop
    Then the marketplace fits without scrolling sideways at 1280, 768, 414, 390 and 375
