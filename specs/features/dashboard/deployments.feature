@browser
Feature: The dashboard: a project's deployments
  A member opens a project and drives its deployments from its page, as `weft deploy`, `weft promote` and
  `weft rollback` do: deploy a branch, watch its build finish, and move production between ready deployments without
  rebuilding, read what each build printed, following it while it runs (decision 0053), and what each ready one runs,
  as its build found it (decision 0080), whether its app runs, idles and when it freezes, or sleeps until the next
  visit (decision 0097), and what its app wrote to its server's disk, which a move or the next deploy
  loses (decision 0082), and that it went over its memory. A build no server can take says why, and one whose server is at work on another says on
  what; both lead to the servers page, where a server is connected or told to take it. Moving production is marked for
  a person: a browser agent is left to ask (decision 0042). A server's agent is played by the steps, through the agent
  API, so builds print and finish when a scenario says.

  Background:
    Given octocat is a member of the team

  Scenario: A member opens a project from the list
    Given the team has a project "shop" from "acme/shop"
    When I open the dashboard
    And I sign in with GitHub as "octocat"
    And I open the project "shop"
    Then I see the heading "shop"
    And I see "acme/shop"
    And I see "No deployments yet"

  Scenario: A deploy is building until a server builds it, then serves production
    Given the team has a project "cart" from "acme/cart"
    And a server is connected
    When I open the project "cart" signed in as "octocat"
    And I deploy the branch "main"
    Then the "Deploy" form closes
    And the newest deployment is of "main" and "building"
    When a server builds every waiting deployment
    Then the newest deployment is of "main" and "ready"
    And the newest deployment serves production

  Scenario: A build no server can take says why where it is shown, and leads to the servers
    Given the team has a project "queue" from "acme/queue"
    And no server of the team takes production apps
    And "queue" is building "main"
    When I open the dashboard
    And I sign in with GitHub as "octocat"
    Then the project "queue" says "Waiting for a server"
    And the project "queue" leads to the servers
    When I open the project "queue"
    Then the newest deployment is of "main" and "Waiting for a server"
    When I follow the newest deployment's link to the servers
    Then I am on the servers page

  Scenario: A build whose server is building something else says what it waits behind, until it is built
    Given the team has a project "press" from "acme/press"
    And the team has a project "inkwell" from "acme/inkwell"
    And "inkwell" is building "draft"
    And a server is building a deployment of "press" that has printed "$ npm ci" then "added 12 packages"
    And "inkwell" is building "draft"
    When I open the dashboard
    And I sign in with GitHub as "octocat"
    Then the project "inkwell" says "Waiting for a server"
    And the project "inkwell" says "is building press, and this build is next in line"
    When I open the project "inkwell"
    Then the newest deployment is of "draft" and "Waiting for a server"
    And the newest deployment waits, for its server "is building press, and this build is next in line"
    And axe finds nothing wrong at desktop and phone widths
    And nothing scrolls sideways on a phone
    When the running build succeeds
    And a server builds every waiting deployment
    Then the newest deployment is of "draft" and "ready"

  Scenario: Rolling back moves production to the deployment before; promoting moves it on again
    Given the team has a project "till" from "acme/till"
    And "till" has two ready deployments of "main"
    When I open the project "till" signed in as "octocat"
    And I roll back production
    Then the deployment before the newest serves production
    And the API says "till" was rolled back
    When I promote the newest deployment
    Then the newest deployment serves production

  Scenario: After a rollback the list is read once more a moment later, until that read is answered
    Given the team has a project "lever" from "acme/lever"
    And "lever" has two ready deployments of "main"
    And the page's timers run as the scenario says
    When I open the project "lever" signed in as "octocat"
    Then the newest deployment serves production
    Given the "deployments list" is slow to come
    When I roll back production
    And the "deployments list" comes
    Then the deployment before the newest serves production
    Given the "deployments list" is slow to come
    When 4 seconds pass
    And the "deployments list" is refused, saying "the database did not answer"
    Then I am told "This list is" old
    And the deployment before the newest serves production
    When 4 seconds pass
    And the "deployments list" comes
    Then I am not told "This list is" old
    Given the "deployments list" is slow to come
    When 40 seconds pass
    Then the page has not asked for the "deployments list"

  Scenario: A build under way is shown as ready after a read was refused, without loading the page again
    Given the team has a project "ferry" from "acme/ferry"
    And a server is connected
    And "ferry" is building "main"
    And the page's timers run as the scenario says
    When I open the project "ferry" signed in as "octocat"
    Then the newest deployment is of "main" and "building"
    And the newest deployment's timer counts on
    Given the "deployments list" is slow to come
    When 3 seconds pass
    And the "deployments list" is refused, saying "the database did not answer"
    Then "the database did not answer" is on the page once
    And I am told "This list is" old
    And the newest deployment is of "main" and "building"
    And the newest deployment's timer stands still, however long no list comes
    And axe finds nothing wrong at desktop and phone widths
    And nothing scrolls sideways on a phone
    When the "deployments list" comes
    Then I am not told "This list is" old
    And the newest deployment's timer counts on
    When a server builds every waiting deployment
    And 3 seconds pass
    And the "deployments list" comes
    Then the newest deployment is of "main" and "ready"
    And the newest deployment serves production
    And I am not told "This list is" old
    And I do not see "the database did not answer"
    And the page never had two of the "deployments list" on their way

  Scenario: A deploy read between its build and production moving is shown in production, without loading the page again
    Given the team has a project "quay" from "acme/quay"
    And a server is connected
    And "quay" is building "main"
    And "quay" is read as ready before production has moved
    When I open the project "quay" signed in as "octocat"
    Then the newest deployment is of "main" and "building"
    When a server builds every waiting deployment
    Then the newest deployment is of "main" and "ready"
    When production has moved
    Then the newest deployment serves production

  Scenario: A list of deployments refused at first is asked for again, and shown when it comes
    Given the team has a project "tide" from "acme/tide"
    And "tide" has two ready deployments of "main"
    And the page's timers run as the scenario says
    And the "deployments list" is slow to come
    When I open the project "tide" signed in as "octocat", and its deployments are still coming
    And the "deployments list" is refused, saying "the database did not answer"
    Then "the database did not answer" is on the page once
    When 3 seconds pass
    And the "deployments list" comes
    Then the newest deployment serves production
    And I do not see "the database did not answer"

  Scenario: An address is shown only on the deployment it opens
    Given the team has a project "stand" from "acme/stand"
    And "stand" has two ready deployments of "main"
    When I open the project "stand" signed in as "octocat"
    Then the newest deployment serves production
    And the newest deployment shows production's address
    And the deployment before the newest shows no address

  Scenario: A preview that was removed offers no address, and production keeps its own
    Given the team has a project "peek" from "acme/peek"
    And "peek" has a ready deployment of "main"
    And "peek" has a ready deployment of "feature/login"
    When I open the project "peek" signed in as "octocat"
    Then the newest deployment shows the address of its preview
    When the preview of "feature/login" in "peek" is removed
    And I load the page again
    Then the newest deployment shows no address
    And the deployment before the newest shows production's address

  Scenario: A member removes a branch's preview, and its deployments say who did
    Given the team has a project "attic" from "acme/attic"
    And "attic" has a ready deployment of "main"
    And "attic" has two ready deployments of "feature/login"
    When I open the project "attic" signed in as "octocat"
    Then only the newest deployment offers to remove its preview
    When I start removing the preview of "feature/login"
    Then the dialog asks "Remove the preview of feature/login?"
    And the dialog holds its words and its buttons, on a phone and on a desktop
    And removing the preview stays shut until "feature/login" is typed
    When I type "feature/login" and remove the preview
    Then the newest deployment was removed by "octocat", with no address and nothing to promote
    And the deployment before the newest was removed by "octocat", with no address and nothing to promote
    And no deployment offers to remove its preview
    And production is served by the oldest deployment, at production's address
    When I open the newest deployment's line
    Then the newest deployment has one line to open, "Run details"
    And I see "No build output is kept for this deployment"
    And axe finds nothing wrong at desktop and phone widths
    And nothing scrolls sideways at 1280px or 375px

  Scenario: A preview stays when its removal is cancelled
    Given the team has a project "porch" from "acme/porch"
    And "porch" has a ready deployment of "main"
    And "porch" has a ready deployment of "feature/login"
    When I open the project "porch" signed in as "octocat"
    And I start removing the preview of "feature/login"
    And I cancel
    Then the button that removes the preview of "feature/login" has the focus
    And the newest deployment shows the address of its preview
    And the API says no deployment of "porch" was removed

  Scenario: A preview that may not be removed any more says why in the dialog
    Given the team has a project "lodge" from "acme/lodge"
    And "lodge" has a ready deployment of "main"
    And "lodge" has a ready deployment of "trunk"
    When I open the project "lodge" signed in as "octocat"
    And I start removing the preview of "trunk"
    And the production branch of "lodge" becomes "trunk"
    And I type "trunk" and am refused
    Then the dialog says "trunk is the project's production branch, which has no preview to remove"
    And the API says no deployment of "lodge" was removed

  Scenario: The dialog that removes a preview stays when a newer deployment of the branch turns ready
    Given the team has a project "alcove" from "acme/alcove"
    And "alcove" has a ready deployment of "main"
    And "alcove" has a ready deployment of "feature/login"
    And "alcove" is building "feature/login"
    When I open the project "alcove" signed in as "octocat"
    And I start removing the preview of "feature/login"
    And I type "feature/lo" to confirm "feature/login"
    And a server builds every waiting deployment
    Then the newest deployment has the preview's address and its button, behind the dialog
    And the dialog still has "feature/lo" typed to confirm "feature/login"
    When I cancel
    Then the button that removes the preview of "feature/login" has the focus
    When I start removing the preview of "feature/login"
    And I type "feature/login" and remove the preview
    Then the newest deployment was removed by "octocat", with no address and nothing to promote

  Scenario: What production serves stays production's row when its branch's preview is removed
    Given the team has a project "mantel" from "acme/mantel"
    And "mantel" has two ready deployments of "main"
    And the production branch of "mantel" becomes "trunk"
    And the preview of "main" in "mantel" is removed
    When I open the project "mantel" signed in as "octocat"
    Then the newest deployment is of "main" and "ready"
    And the newest deployment serves production
    And the newest deployment shows production's address
    And the newest deployment offers "Roll back"
    And the deployment before the newest was removed by "the operator's token", with no address and nothing to promote

  Scenario: Removing a preview waits for a person when a browser agent asks
    Given the team has a project "shed" from "acme/shed"
    And "shed" has a ready deployment of "main"
    And "shed" has a ready deployment of "feature/login"
    When I open the project "shed" signed in as "octocat"
    Then the button "Remove preview feature/login" is marked for a person to confirm
    When I start removing the preview of "feature/login"
    Then removing is marked for a person to confirm

  Scenario: A preview of a long branch is removed on a phone, with nothing sideways
    Given the team has a project "ladder" from "acme/ladder"
    And "ladder" has a ready deployment of "main"
    And "ladder" has a ready deployment of "fix-update-express-and-all-of-its-middleware-to-latest-major"
    When I open the project "ladder" signed in as "octocat"
    Then nothing scrolls sideways at 1280px or 375px
    And on a phone, the newest deployment's buttons stand under its text, side by side
    And axe finds nothing wrong at desktop and phone widths

  Scenario: A preview whose branch was deleted on GitHub says which day it goes, until the branch is pushed
    Given the team has a project "larder" from "acme/larder"
    And "larder" has a ready deployment of "main"
    And "larder" has a ready deployment of "fix-update-express-and-all-of-its-middleware-to-latest-major"
    When GitHub says that "fix-update-express-and-all-of-its-middleware-to-latest-major" of "acme/larder" was deleted
    And I open the project "larder" signed in as "octocat"
    Then the newest deployment says the day it goes, 7 days from now, under its address
    And only the newest deployment offers to remove its preview
    And nothing scrolls sideways at 1280px or 375px
    And axe finds nothing wrong at desktop and phone widths
    When GitHub says that "fix-update-express-and-all-of-its-middleware-to-latest-major" of "acme/larder" was pushed
    And I load the page again
    Then the newest deployment is of "fix-update-express-and-all-of-its-middleware-to-latest-major" and "building"
    And the newest deployment's run steps are drawn
    And the deployment before the newest shows its preview's address
    And no deployment says a day it goes

  Scenario: What production serves says no day when its branch was deleted on GitHub
    Given the team has a project "cellar" from "acme/cellar"
    And "cellar" has a ready deployment of "main"
    And the production branch of "cellar" becomes "trunk"
    When GitHub says that "main" of "acme/cellar" was deleted
    And I open the project "cellar" signed in as "octocat"
    Then the newest deployment serves production
    And the newest deployment shows production's address
    And no deployment says a day it goes

  Scenario: Moving production waits for a person when a browser agent asks
    Given the team has a project "kiosk" from "acme/kiosk"
    And "kiosk" has two ready deployments of "main"
    When I open the project "kiosk" signed in as "octocat"
    Then every control that moves production is marked for a person to confirm

  Scenario: A branch git could read as an option is refused, and says why
    Given the team has a project "stall" from "acme/stall"
    When I open the project "stall" signed in as "octocat"
    And I deploy the branch "-x"
    Then I see "is not a branch name git allows"
    And the API lists no deployments of "stall"

  Scenario: A deployment's build output is read on its row, and follows the build as it runs
    Given the team has a project "mill" from "acme/mill"
    And a server is building a deployment of "mill" that has printed "$ npm ci" then "added 12 packages"
    When I open the project "mill" signed in as "octocat"
    And I open the newest deployment's build output
    Then its build output shows "$ npm ci" then "added 12 packages"
    When the build prints "Error: the build ran out of pages" and fails
    Then the newest deployment is of "main" and "failed"
    And its build output shows "added 12 packages" then "Error: the build ran out of pages"

  Scenario: A deployment with no build output kept says so
    Given the team has a project "kiln" from "acme/kiln"
    And "kiln" has two ready deployments of "main"
    When I open the project "kiln" signed in as "octocat"
    And I open the newest deployment's build output
    Then I see "No build output is kept for this deployment"

  Scenario: A finished deployment has one line to open, with all there is to read of it under it
    Given the team has a project "folio" from "acme/folio"
    And the newest deployment of "folio", of the branch "broken", failed
    And a server is building a deployment of "folio" that has printed "$ npm ci" then "added 12 packages"
    And the running build succeeds, running a web process and a cron calling "/api/nightly"
    And the build logs the page reads are counted
    When I open the project "folio" signed in as "octocat"
    Then the newest deployment has one line to open, "Runs a web process and 1 cron job"
    And the deployment before the newest has one line to open, "Run details"
    And the deployment before the newest says why it failed, "the build exited with 1"
    And the page has read no build log
    When I open the newest deployment's line
    Then it lists "A web process, python3 server.py"
    And the live deploy timeline lists the steps "Clone", "Build", "Health check", "Cutover"
    And its build output shows "$ npm ci" then "added 12 packages"
    And the newest deployment has one line to open, "Runs a web process and 1 cron job"
    And the newest deployment has no "Raw logs" button
    And axe finds nothing wrong at desktop and phone widths
    And nothing scrolls sideways at 1280px or 375px

  Scenario: A build under way keeps its card, and one line that stays open once it is ready
    Given the team has a project "forge" from "acme/forge"
    And "forge" has two ready deployments of "main"
    And a server is building a deployment of "forge" that has printed "$ npm ci" then "added 12 packages"
    When I open the project "forge" signed in as "octocat"
    Then the live deploy timeline is on the newest deployment
    And the newest deployment has one line to open, "Build output"
    When I open the newest deployment's line
    Then its build output shows "$ npm ci" then "added 12 packages"
    When the running build succeeds, running a web process and a cron calling "/api/nightly"
    Then the newest deployment has one line to open, "Runs a web process and 1 cron job"
    And it lists "A web process, python3 server.py"
    And its build output shows "$ npm ci" then "added 12 packages"

  Scenario: A build log that cannot be read says so under the deployment's line
    Given the team has a project "vault" from "acme/vault"
    And "vault" has two ready deployments of "main"
    And the build logs of "vault" cannot be read
    When I open the project "vault" signed in as "octocat"
    And I open the newest deployment's line
    Then the newest deployment says its build log could not be read

  Scenario: Each ready deployment says what it runs, and production where its background jobs go
    Given the team has a project "mailer" from "acme/mailer"
    And "mailer" has two ready deployments of "main"
    And a server built "mailer" and said it runs a web process, the worker "emails" and a cron calling "/api/nightly"
    And "mailer" queued a job for "/api/send" with "to=ada"
    When I open the project "mailer" signed in as "octocat"
    Then the newest deployment says "Runs a web process, 1 worker, 1 cron job and background jobs"
    And the deployment before the newest says nothing of what it runs
    When I open what the newest deployment runs
    Then it lists "A web process, python3 server.py"
    And it lists "The worker emails, python3 emails.py"
    And it lists "A cron job calling /api/nightly at 0 3 * * *"
    And it lists "Background jobs the app queues, to /api/send"
    And axe finds nothing wrong at desktop and phone widths
    And nothing scrolls sideways on a phone

  Scenario: A long branch, and a long path of a cron job, are read whole on their rows
    Given the team has a project "long-names" from "acme/long-names"
    And the newest deployment of "long-names", of the branch "fix_update_express_and_all_of_its_middleware_packages_to_latest_major", failed
    And a server built "long-names" and said it runs a web process, the worker "emails" and a cron calling "/api/send_every_reminder_that_is_due_to_customers_who_asked_for_one"
    When I open the project "long-names" signed in as "octocat"
    Then all of "fix_update_express_and_all_of_its_middleware_packages_to_latest_major" can be read at desktop and phone widths
    When I open what the newest deployment runs
    Then all of "send_every_reminder_that_is_due_to_customers_who_asked_for_one" can be read at desktop and phone widths
    And nothing scrolls sideways on a phone

  Scenario: A deployment whose app keeps files on its server's disk is warned of, with where they are
    Given the team has a project "ledger" from "acme/ledger"
    And "ledger" has two ready deployments of "main"
    And the server says the newest deployment of "ledger" wrote 2 files of 8192 bytes, in "data/uploads/" and "db.sqlite3"
    When I open the project "ledger" signed in as "octocat"
    Then the newest deployment warns "Writes to its server's disk: 2 files, 8.0 KB, in data/uploads/ and db.sqlite3."
    And it says the files are lost when it moves, and to keep them in a database or the team's bucket
    And the deployment before the newest says nothing of its server's disk
    And axe finds nothing wrong at desktop and phone widths
    And nothing scrolls sideways on a phone

  Scenario: The disk warning stands above the line that a first deployment opens by itself
    Given the team has a project "abacus" from "acme/abacus"
    And a server is building a deployment of "abacus" that has printed "$ npm ci" then "added 12 packages"
    And the running build succeeds, running a web process and a cron calling "/api/nightly"
    And the server says the newest deployment of "abacus" wrote 2 files of 8192 bytes, in "data/uploads/" and "db.sqlite3"
    When I open the project "abacus" signed in as "octocat"
    Then the newest deployment's build output is open
    And the newest deployment's disk warning stands above its line at desktop and phone widths

  Scenario: A deployment says whether its app runs, when an idle one freezes, and that a frozen one wakes on the next visit
    Given the team has a project "naps" from "acme/naps"
    And "naps" has two ready deployments of "main"
    And the server says the newest deployment of "naps" was last opened 4 minutes ago and freezes after 15, and the one before it is frozen
    When I open the project "naps" signed in as "octocat"
    Then the newest deployment is "Idle", and says "Idle for 4 minutes: freezes in 11 unless someone opens it."
    And the deployment before the newest is "Frozen", and says "Frozen: the next visit wakes it."
    And axe finds nothing wrong at desktop and phone widths
    And nothing scrolls sideways on a phone

  Scenario: An app that went over its memory says so, production above the list and a preview on its row, and leads to its setting
    Given the team has a project "glutton" from "acme/glutton"
    And "glutton" has a ready deployment of "main"
    And "glutton" has a ready deployment of "feature/login"
    And the server says production of "glutton" went over its 128 MB of memory 4 minutes ago, 3 times in a day, and the preview over its 256 MB 2 minutes ago, once
    And what stands above the list of deployments is noted as the list is first drawn
    When I open the project "glutton" signed in as "octocat"
    Then above the list it says "Production went over its 128 MB of memory 4 minutes ago and was started again (3 times in the last 24 hours). Give it more in Settings, then deploy."
    And that line came with the list, not after it
    And the newest deployment is "Running", and says "Went over its 256 MB of memory 2 minutes ago and was started again."
    And production's own row is "Running", and says nothing of its memory
    And axe finds nothing wrong at desktop and phone widths
    And nothing scrolls sideways on a phone
    When I follow "Settings" on the newest deployment's row with the keyboard
    Then the open tab is "Settings"
    When I move to the tab "Deployments"
    And I follow "Settings" above the list of deployments
    Then the open tab is "Settings"

  Scenario: Why production's server could not build a deployment is read whole on its row, however long a word in it is
    Given the team has a project "stuck" from "acme/stuck"
    And "stuck" has two ready deployments of "main"
    And the server says it serves the one before the newest deployment of "stuck", for the build of the newest failed with a word of 200 letters
    When I open the project "stuck" signed in as "octocat"
    Then the newest deployment says it could not be built, and the whole of why is inside its row at desktop and phone widths

  Scenario: Where production runs on two servers and one has yet to build it, only that server's visitors get the one before
    Given the team has a project "twofold" from "acme/twofold"
    And "twofold" has two ready deployments of "main"
    And production of "twofold" runs on "srv_home" and the test server, which says it has yet to build the newest and serves the one before
    When I open the project "twofold" signed in as "octocat"
    Then the newest deployment says that until the test server has built it, only its visitors get the one before
    And axe finds nothing wrong at desktop and phone widths
    And nothing scrolls sideways on a phone

  Scenario: Where every server production runs on has yet to build it, all of them are named and all visitors get the one before
    Given the team has a project "bothbehind" from "acme/bothbehind"
    And "bothbehind" has two ready deployments of "main"
    And production of "bothbehind" runs on "srv_home" and the test server, which both say they have yet to build the newest and serve the one before
    When I open the project "bothbehind" signed in as "octocat"
    Then the newest deployment says that until "srv_home" and the test server have built it, visitors get the one before
    And axe finds nothing wrong at desktop and phone widths
    And nothing scrolls sideways on a phone

  Scenario: Where production's two servers have yet to build it and say different things, each is told of on a line of its own
    Given the team has a project "unlike" from "acme/unlike"
    And "unlike" has two ready deployments of "main"
    And production of "unlike" runs on "srv_home", which could not build the newest for "no space left on device", and the test server, which has yet to, and both serve the one before
    When I open the project "unlike" signed in as "octocat"
    Then the newest deployment's row says these of production's servers, each on a line of its own, at desktop and phone widths:
      | Not built on srv_browser yet. Until it is, srv_browser's visitors get main@aaaaaaa. |
      | srv_home could not build it, and tries again. Until it can, srv_home's visitors get main@aaaaaaa. Why: no space left on device |

  Scenario: A deployment says what of its configuration Weft read but does not do, folded under a count
    Given the team has a project "warned" from "acme/warned"
    And a server built "warned", warning "regions: Weft runs every app on the team's own servers"
    When I open the project "warned" signed in as "octocat"
    Then the newest deployment says "1 configuration warning"
    When I open the newest deployment's configuration warnings
    Then its warnings list "regions: Weft runs every app on the team's own servers"

  Scenario: A deployment shows its commit title beside the SHA, and opens the description only when there is one
    Given the team has a project "notes" from "acme/notes"
    And a server is connected
    And "notes" has a ready deployment of "main" whose commit "aaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaa" says "Fix the cart" with description "It dropped the last item."
    And "notes" has a ready deployment of "main" whose commit "bbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbb" says only "Bump deps"
    When I open the project "notes" signed in as "octocat" watching for page errors
    Then the newest deployment shows commit "bbbbbbb" titled "Bump deps"
    And the newest deployment offers no commit description
    And the deployment before the newest shows commit "aaaaaaa" titled "Fix the cart"
    When I show the commit description on the deployment before the newest
    Then that deployment shows the commit description "It dropped the last item."
    When I hide the commit description on the deployment before the newest
    Then that deployment hides the commit description
    And axe finds nothing wrong at desktop and phone widths
    And nothing scrolls sideways at 1280px or 375px
    And the page held no console error, threw nothing, and no request answered 4xx or 5xx

  Scenario: A project that is not the team's is not found
    When I open the project "nowhere" signed in as "octocat"
    Then I see "no project called nowhere"

  Scenario: The project page reads well for everyone, on a desktop and on a phone
    Given the team has a project "market" from "acme/market"
    And "market" has two ready deployments of "main"
    And a server is building a deployment of "market" that has printed "$ npm ci" then "a-line-with-no-spaces-in-it-that-is-longer-than-a-phone-is-wide-and-must-wrap-rather-than-scroll"
    When I open the project "market" signed in as "octocat"
    And I open the newest deployment's build output
    Then axe finds nothing wrong at desktop and phone widths
    And nothing scrolls sideways on a phone
