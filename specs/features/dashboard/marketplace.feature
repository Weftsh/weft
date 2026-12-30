@browser
Feature: The dashboard: the marketplace's catalog and the team's services
  A member finds the team's own services first, then the curated catalog. While everything in it is Coming soon the page
  has no form to install one, says that none of it can be installed yet, and shows nothing that works only in a picture.
  An app that is available is installed from its line, and its card says how far it is (decision 0214).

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

  Scenario: A member installs an app on a server of their choice and sees it start
    Given the page's timers run as the scenario says
    And one app can be installed from the catalog, "Self-Hosted Neon"
    And the servers that can run it are "srv_1, srv_2"
    And the team has a project "shop" from "acme/shop"
    When I open the marketplace signed in as "octocat"
    Then I see "Runs on your own server and takes 512 MB of its memory."
    When I press "Install Self-Hosted Neon"
    Then the form offers the servers "The one with the most room, srv_1 (203.0.113.1), srv_2 (203.0.113.2)"
    And the form says before its button "If its server is lost, only its backups remain: it has none until you make or schedule one."
    And axe finds nothing wrong at desktop and phone widths
    And nothing scrolls sideways on a phone
    And pictures are taken of the marketplace as "form"
    When I name it "shop-db"
    And I choose the server "srv_2 (203.0.113.2)"
    And I install it
    Then the control plane is asked for "shop-db" on "srv_2"
    And the "Install Self-Hosted Neon" form closes, saying "shop-db is under"
    And the card of "shop-db" says "Starting"
    And the card of "shop-db" offers only to delete it
    When "shop-db" is "provisioning" 3 seconds later, as its server says: "fetching its image"
    Then the card of "shop-db" says "Starting: fetching its image"
    And pictures are taken of the marketplace as "starting"
    When "shop-db" is "running" 3 seconds later, as its server says: ""
    Then the card of "shop-db" says "Running"
    And the page does not read the services again by itself
    And the first thing to do on the card of "shop-db" is "Link a project"
    And "Nothing is backed up yet" stands beside "Choose a bucket for shop-db" on the card of "shop-db"
    And axe finds nothing wrong at desktop and phone widths
    And nothing scrolls sideways on a phone
    And pictures are taken of the marketplace as "running"

  Scenario: With one server that can run it there is nothing to choose, and a refusal keeps what was typed
    Given one app can be installed from the catalog, "Self-Hosted Neon"
    And the servers that can run it are "srv_1"
    And the control plane refuses to install it: "the team already has a marketplace service named shop-db"
    When I open the marketplace signed in as "octocat"
    And I press "Install Self-Hosted Neon"
    Then I see "It goes on srv_1 (203.0.113.1), the one server that can run it."
    And the form says before its button "If its server is lost, only its backups remain: it has none until you make or schedule one."
    And the form asks for no server
    When I name it "shop-db"
    And I install it
    Then the control plane is asked for "shop-db" on "srv_1"
    And I see "the team already has a marketplace service named shop-db"
    And the form still says "shop-db"
    And axe finds nothing wrong at desktop and phone widths
    And nothing scrolls sideways on a phone
    And pictures are taken of the marketplace as "refused"

  Scenario Outline: A service that <status> says why
    Given one app can be installed from the catalog, "Self-Hosted Neon"
    And the service "shop-db" is "<status>", as its server says: "<why>"
    When I open the marketplace signed in as "octocat"
    Then the card of "shop-db" says "<says>"

    Examples:
      | status  | why                               | says                                       |
      | failed  | postgres:16-alpine was not found  | Failed: postgres:16-alpine was not found   |
      | stopped | srv_1 has less than 5% disk free  | Stopped: srv_1 has less than 5% disk free  |

  Scenario: A service whose server is offline says so
    Given one app can be installed from the catalog, "Self-Hosted Neon"
    And the server of "shop-db" has been offline for 5 minutes
    When I open the marketplace signed in as "octocat"
    Then the card of "shop-db" says "Its server, srv_1, is offline: nothing is known of it since 5 minutes ago."
    And axe finds nothing wrong at desktop and phone widths
    And nothing scrolls sideways on a phone

  Scenario: A service is backed up one last time before it is deleted, and its card says so until it is gone
    Given the page's timers run as the scenario says
    And the team's "running" service "shop-db" can be deleted, and is linked to "shop"
    When I open the marketplace signed in as "octocat"
    And I ask to delete "shop-db"
    Then the dialog tells a person and a browser agent "shop-db is backed up one last time to its bucket, and deleted with everything it holds only once that backup is complete. If the backup fails, nothing is deleted. What apps write while it is made may not be in it. shop loses the variables shop-db set, and is deployed again without them. Its completed backups stay, for another neon service to be restored from."
    And the box to delete it without a last backup is not ticked
    And axe finds nothing wrong at desktop and phone widths
    And nothing scrolls sideways on a phone
    And pictures are taken of the marketplace as "delete"
    When I type "shop-db" and delete the service
    Then the dialog has closed, and the control plane was asked to delete "shop-db" with a last backup
    And the card of "shop-db" says "Running, and being backed up: deleted once this last backup is complete"
    And on the card of "shop-db" "Delete" can be pressed and "Back up now" cannot
    And pictures are taken of the marketplace as "last-backup"
    When 5 seconds later its last backup is complete and "shop-db" is gone
    Then the page has no card of "shop-db"
    And the page does not read the services again by itself

  Scenario: A service whose last backup failed is still there, and says why
    Given the page's timers run as the scenario says
    And the team's "running" service "shop-db" can be deleted, and is linked to "shop"
    When I open the marketplace signed in as "octocat"
    And I ask to delete "shop-db"
    And I type "shop-db" and delete the service
    Then the card of "shop-db" says "Running, and being backed up: deleted once this last backup is complete"
    When 5 seconds later the last backup of "shop-db" has failed: "the bucket is full"
    Then the card of "shop-db" says "Running: not deleted, as its last backup failed: the bucket is full"
    And on the card of "shop-db" "Delete" can be pressed and "Back up now" can too
    And the page does not read the services again by itself

  Scenario: A service that cannot be backed up is deleted once the box is ticked and what is lost was read
    Given the team's "stopped" service "shop-db" can be deleted, and is linked to "shop"
    And the control plane refuses to delete it: "shop-db is not deleted, as it cannot be backed up first: it is stopped. Wait until it runs."
    When I open the marketplace signed in as "octocat"
    And I ask to delete "shop-db"
    And I type "shop-db" and press delete
    Then the dialog stays open, saying "shop-db is not deleted, as it cannot be backed up first: it is stopped. Wait until it runs."
    And "shop-db" is still typed in it
    When I tick the box to delete it without a last backup, and what is lost is still being read
    Then the dialog tells a person and a browser agent "Reading what is lost without a last backup… shop loses the variables shop-db set, and is deployed again without them."
    And the dialog no longer says why a delete was refused
    And the delete button is shut
    When what is lost is read: "What was written since its newest complete backup, begun 2026-12-28 03:00 UTC, is lost."
    Then the dialog tells a person and a browser agent "What was written since its newest complete backup, begun 2026-12-28 03:00 UTC, is lost. shop loses the variables shop-db set, and is deployed again without them."
    And the dialog no longer says why a delete was refused
    And "shop-db" is still typed in it
    And axe finds nothing wrong at desktop and phone widths
    And nothing scrolls sideways on a phone
    And pictures are taken of the marketplace as "delete-without"
    When I press delete
    Then the dialog has closed, and the control plane was asked to delete "shop-db" without one
    And the page has no card of "shop-db"

  Scenario: Nothing is deleted without a last backup while what is lost cannot be read
    Given the team's "stopped" service "shop-db" can be deleted, and is linked to "shop"
    And the control plane refuses to delete it: "shop-db is not deleted, as it cannot be backed up first: it is stopped. Wait until it runs."
    And the control plane cannot say what is lost: "the database is not answering"
    When I open the marketplace signed in as "octocat"
    And I ask to delete "shop-db"
    And I type "shop-db" and press delete
    Then the dialog stays open, saying "shop-db is not deleted, as it cannot be backed up first: it is stopped. Wait until it runs."
    When I tick the box to delete it without a last backup
    Then the dialog tells a person and a browser agent "What is lost without a last backup could not be read: the database is not answering. Untick the box to go on, or to try again. shop loses the variables shop-db set, and is deployed again without them."
    And the dialog no longer says why a delete was refused
    And the delete button is shut
    And pictures are taken of the marketplace as "delete-unread"
    When I untick the box to delete it without a last backup
    Then the delete button is open
    When I tick the box to delete it without a last backup
    And I close the dialog and ask to delete "shop-db" again
    Then the box to delete it without a last backup is not ticked
    And the dialog tells a person and a browser agent "shop-db is backed up one last time to its bucket, and deleted with everything it holds only once that backup is complete. If the backup fails, nothing is deleted. What apps write while it is made may not be in it. shop loses the variables shop-db set, and is deployed again without them. Its completed backups stay, for another neon service to be restored from."

  Scenario: A delete without a last backup that is refused says why
    Given the team's "running" service "shop-db" can be deleted, and is linked to "shop"
    And the control plane refuses to delete it even without a last backup: "the database is not answering"
    When I open the marketplace signed in as "octocat"
    And I ask to delete "shop-db"
    And I tick the box to delete it without a last backup
    And I type "shop-db" and press delete
    Then the dialog stays open, saying "the database is not answering"
    And "shop-db" is still typed in it

  Scenario: What is lost without a last backup is not said, nor meant, once the box is unticked again
    Given the team's "running" service "shop-db" can be deleted, and is linked to "shop"
    When I open the marketplace signed in as "octocat"
    And I ask to delete "shop-db"
    And I type "shop-db" in the dialog
    And I tick the box to delete it without a last backup, and what is lost is still being read
    And I untick the box to delete it without a last backup
    And what is lost is read: "It has no complete backup, so all it holds is lost."
    Then the delete button is open
    When I press delete
    Then the dialog has closed, and the control plane was asked to delete "shop-db" with a last backup

  Scenario Outline: A service that never ran, <how>, is deleted with nothing to back up
    Given the team's "<status>" service "shop-db" never ran
    When I open the marketplace signed in as "octocat"
    And I ask to delete "shop-db"
    Then the dialog tells a person and a browser agent "shop-db never ran, so there is nothing to back up."
    And the dialog has no box to tick
    When I type "shop-db" and delete the service
    Then the dialog has closed, and the control plane was asked to delete "shop-db" with a last backup
    And the page has no card of "shop-db"

    Examples:
      | how                 | status       |
      | as it still starts  | provisioning |
      | as it failed before | failed       |

  Scenario: A service that failed after it had run is backed up before it is deleted, unless the box is ticked
    Given the team's "failed" service "shop-db" can be deleted, and is linked to "shop"
    When I open the marketplace signed in as "octocat"
    And I ask to delete "shop-db"
    Then the dialog tells a person and a browser agent "shop-db is backed up one last time to its bucket, and deleted with everything it holds only once that backup is complete. If the backup fails, nothing is deleted. What apps write while it is made may not be in it. shop loses the variables shop-db set, and is deployed again without them. Its completed backups stay, for another neon service to be restored from."
    And the box to delete it without a last backup is not ticked
