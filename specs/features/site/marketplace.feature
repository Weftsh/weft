@browser
Feature: weft.sh Marketplace landing page
  /marketplace is an index: what an app needs, and each app of the domain's catalog (held JSON) that answers it, a line
  each. What is true of every app on it is said once, and nothing on it asks for a click that leads nowhere: an app's name leads to /marketplace/<slug>, the
  plan for it, which says before anything else that it cannot be installed yet.

  Scenario: The marketplace lists what there is for each need, and says once that none can be installed yet
    When a visitor opens "/marketplace"
    Then the marketplace shows every catalog app from the held JSON, under the need it answers
    And it says once that none can be installed yet, and gives none a button
    And Postgres is said to be first, with its backups in the visitor's own bucket
    And each app's name leads to the plan for it, and is the only link beside it

  Scenario: The whole list is read in a screen and a half
    When a visitor opens the marketplace catalog on a desktop
    Then each app takes a line of the list and not a screen of it
    When a visitor opens the marketplace catalog on a phone
    Then each app takes a few lines of the list and not a screen of it

  Scenario: The list fits without sideways scroll
    When a visitor opens the marketplace catalog on a desktop
    Then the marketplace fits without scrolling sideways at 1280, 768, 414, 390 and 375

  Scenario: Self-Hosted Neon's page is the plan for it, and says so first
    When a visitor opens "/marketplace/neon"
    Then the page names "Self-Hosted Neon" and says beside its name that it cannot be installed yet
    And it says why to run it on your VPS, what will run there and how it will work
    And it gives no command to install it
    And it shows how to give a project the Postgres you have, for production, and says what a preview gets
    And the plan fits without scrolling sideways at 1280, 768, 414, 390 and 375

  Scenario: Every catalog app has a page of its own that says it is a plan
    When a visitor opens each catalog app's page
    Then each names its app and says beside its name that it cannot be installed yet
    And each has a title and a description of its own, and the description says it is planned

  Scenario: An app's page opens on a drawing of the plan, and says what will run there once
    # Twenty of the pages opened on a card of three rows, and gave the same rows word for word further down.
    When a visitor opens each catalog app's page
    Then each opens on a drawing that names the app and says it is not built
    And no drawing gives a sentence of the list of what will run on the server

  Scenario: No app's page says an app reaches it on the same machine or network
    # A service may run on another of the team's servers: it is reached by its private name (decision 0214).
    When a visitor opens each catalog app's page
    Then none says "localhost", "LAN" or "VPC-local"

  # The tag has these read the site built from tests/first-available.ts: today's catalog, with Self-Hosted Neon available.
  @first-available
  Scenario: The day an app can be installed, the list says once which one, and that the others are planned
    When a visitor opens "/marketplace"
    Then it says once that "Self-Hosted Neon" can be installed and that the others are planned
    And the list's description and its line in llms.txt say so too, and none says that nothing can be installed
    And each app's name leads to the plan for it, and is the only link beside it
    And the marketplace fits without scrolling sideways at 1280, 768, 414, 390 and 375

  @first-available
  Scenario: The page of an app that can be installed says what it needs and how to install and link it
    When a visitor opens "/marketplace/neon"
    Then the page names "Self-Hosted Neon" and says beside its name that it is available, and the memory it needs free
    And it gives the command that installs it and the one that links it
    And its drawing is solid, and neither the page nor its description speaks of a plan
    And it says that a server which runs apps as plain processes, or under gVisor, takes no service
    And the marketplace fits without scrolling sideways at 1280, 768, 414, 390 and 375

  @first-available
  Scenario: Self-Hosted Neon's page says plainly what it is not
    When a visitor opens "/marketplace/neon"
    Then it says that it is Postgres 16 and not Neon's own software
    And it says that it is one server with no copies, backed up when you ask or on a schedule
    And it says that a lost server leaves the last dump, without what was written since
    And it shows how to give a project the Postgres you have, for production, and says what a preview gets

  @first-available
  Scenario: The others are still planned the day one app can be installed
    When a visitor opens "/marketplace/valkey"
    Then the page names "Valkey" and says beside its name that it cannot be installed yet
    And it gives no command to install it

  Scenario: An app that can be installed with no words of its own for that day stops the site's build
    Then "logto" set to available with no text for it stops the build, and is named
