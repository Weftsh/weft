@browser
Feature: The dashboard: marketplace catalog while Neon is Coming soon
  A member finds the team's own services first, then the curated catalog. Everything in it is Coming soon until a server
  can run it, so the page has no provision form, says that none of it can be installed yet, and shows nothing that works
  only in a picture (decision 0214).

  Background:
    Given octocat is a member of the team

  Scenario: A member browses the marketplace catalog
    When I open the marketplace signed in as "octocat"
    Then the team's services come before the catalog
    And I see "To use a database you already have, set DATABASE_URL in a project's Variables."
    And I see "None can be installed yet."
    And the catalog says of "Self-Hosted Neon" "Postgres 16, backed up to your own bucket"
    And the page offers no control for what it cannot do yet
    And the marketplace page fits desktop and phone widths
    And axe finds nothing wrong at desktop and phone widths
    And nothing scrolls sideways on a phone

  Scenario: The main nav leads to the marketplace
    When I open the dashboard signed in as "octocat"
    Then the main nav leads to the marketplace

  Scenario: A backup asked for is read again until it can be restored
    Given the team has the service "shop-db" with no backup yet
    When I open the marketplace signed in as "octocat"
    And I back up "shop-db"
    Then the newest backup of "shop-db" is "pending"
    When the backup of "shop-db" is done
    And I refresh the backups of "shop-db"
    Then "shop-db" can be restored from its newest backup

  Scenario: The button that changes where a service's backups go is named by the words it shows
    Given the team has the service "shop-db" with no backup yet
    When I open the marketplace signed in as "octocat"
    Then axe finds nothing wrong at desktop and phone widths
    When I press "Change bucket for shop-db"
    Then the form for where "shop-db" is backed up is open

  Scenario: A service is backed up to the bucket the team has connected, with no key typed again
    Given the team has the service "shop-db" with no backup yet
    And the team has connected the bucket "acme-weft"
    When I open the marketplace signed in as "octocat"
    Then "shop-db" is backed up to "dumps, a bucket you chose"
    When I press "Change bucket for shop-db"
    Then the team's bucket "acme-weft" is offered for "shop-db" before the form for another
    And axe finds nothing wrong at desktop and phone widths
    And nothing scrolls sideways on a phone
    When I have "shop-db" backed up to the team's bucket at "0 4 * * *"
    Then the control plane is asked for the team's own bucket at "0 4 * * *", and is sent no key
    And "shop-db" is backed up to "The team's bucket, acme-weft"
    And "shop-db" is backed up to "On the schedule 0 4 * * *"

  Scenario: A schedule a service has is kept when its bucket is chosen again, and leaving it empty says what that does
    Given the team has the service "shop-db" with no backup yet
    And "shop-db" is backed up at "0 4 * * *"
    And the team has connected the bucket "acme-weft"
    When I open the marketplace signed in as "octocat"
    And I press "Change bucket for shop-db"
    Then the team's bucket form for "shop-db" says "Left empty, it is backed up only when asked."
    When I have "shop-db" backed up to the team's bucket
    Then the control plane is asked for the team's own bucket at "0 4 * * *", and is sent no key

  Scenario: A service says that nothing is backed up once the team has another bucket, until one is chosen again
    Given the team has the service "shop-db" with no backup yet
    And "shop-db" is backed up at "0 4 * * *"
    And "shop-db" was backed up to the team's bucket "acme-old", which the team has no more
    And the team has connected the bucket "acme-weft"
    When I open the marketplace signed in as "octocat"
    Then "shop-db" is backed up to "Nothing is backed up: acme-old is not the team's bucket any more."
    And the card of "shop-db" does not say "On the schedule"
    And axe finds nothing wrong at desktop and phone widths
    And nothing scrolls sideways on a phone
    When I press "Change bucket for shop-db"
    And I have "shop-db" backed up to the team's bucket at "0 4 * * *"
    Then "shop-db" is backed up to "The team's bucket, acme-weft"

  Scenario: A team with no bucket is offered only the form for another
    Given the team has the service "shop-db" with no backup yet
    And the team has connected no bucket
    When I open the marketplace signed in as "octocat"
    And I press "Change bucket for shop-db"
    Then the form for where "shop-db" is backed up is open
    And the team's bucket is not offered for "shop-db"

  Scenario: A service leads to each project linked to it, however short the project's name
    Given the team has the service "shop-db" linked to "ui"
    When I open the marketplace signed in as "octocat"
    Then "shop-db" leads to the variables of "ui"
    And axe finds nothing wrong at desktop and phone widths
    And nothing scrolls sideways on a phone
