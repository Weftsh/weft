@browser
Feature: The dashboard: live run timeline
  While a deploy builds or a server provisions, the dashboard shows a Live Run Timeline card: collapsed
  with step progress and elapsed time, expandable to discrete steps with live sub-status from
  `weft:progress` log lines, a retry branch that collapses to a ↻ N pill, and raw logs one click away.
  Idle list rows stay flat, and so does a connected server that waits for its key: Weft is not at work on it. The card holds at phone and desktop widths in light and dark.

  Background:
    Given octocat is a member of the team

  Scenario: An active deploy shows the live timeline, advances from progress logs, retries, then raw logs
    Given the team has a project "loom" from "acme/loom"
    And a server is connected
    And a server is building a deployment of "loom" that has printed "weft:progress step=clone done" then "weft:progress step=build sub=npm-ci"
    When I open the project "loom" signed in as "octocat"
    Then the live deploy timeline is on the newest deployment
    And the live deploy timeline says "Step 2 of 4"
    And the live deploy timeline's header lines up with the steps under it
    When I expand the live deploy timeline on the newest deployment
    Then the live deploy timeline lists the steps "Clone", "Build", "Health check", "Cutover"
    And the live deploy timeline shows the step "Build" as active with "npm-ci"
    When the build prints the progress "weft:progress step=build retry=2 reason=registry-timeout"
    Then the live deploy timeline shows a retry "Retry 2: registry-timeout"
    When the build prints the progress "weft:progress step=build done" then "weft:progress step=health sub=GET-/"
    Then the live deploy timeline shows the step "Build" complete with retries "↻ 2"
    And the live deploy timeline shows the step "Health check" as active with "GET-/"
    When the build prints the line "added 12 packages"
    And I open raw logs from the live deploy timeline on the newest deployment
    Then the newest deployment's build output is open

  Scenario: Build output leaves out the lines Weft writes to itself, and the timeline still shows each step from them
    Given the team has a project "tuft" from "acme/tuft"
    And a server is connected
    And a server is building a deployment of "tuft" that has printed "weft:progress step=clone done" then "weft:progress step=build sub=npm-ci"
    When I open the project "tuft" signed in as "octocat"
    Then I see "Nothing printed yet."
    And the live deploy timeline says "Step 2 of 4"
    When the build prints the line "docs: weft:progress is a word of Weft's"
    And the build prints the progress "weft:progress step=build done" then "weft:progress step=health sub=GET-/"
    Then the live deploy timeline says "Step 3 of 4"
    And the newest deployment's build output is "docs: weft:progress is a word of Weft's" and no other line
    And axe finds nothing wrong at desktop and phone widths
    And nothing scrolls sideways on a phone

  Scenario: A finished build that printed only lines Weft writes to itself has no build output
    Given the team has a project "heddle" from "acme/heddle"
    And a server is connected
    And a server is building a deployment of "heddle" that has printed "weft:progress step=clone done" then "weft:progress step=build done"
    When I open the project "heddle" signed in as "octocat"
    Then I see "Nothing printed yet."
    When the running build succeeds
    Then I see "No build output is kept for this deployment."
    When I open Run details on the newest deployment
    Then the live deploy timeline lists the steps "Clone", "Build", "Health check", "Cutover"

  Scenario: Idle ready deployments do not show the live timeline until Run details is opened
    Given the team has a project "calm" from "acme/calm"
    And "calm" has two ready deployments of "main"
    When I open the project "calm" signed in as "octocat"
    Then no live run timeline is on the deployments list
    When I open Run details on the newest deployment
    Then the live deploy timeline is on the newest deployment

  Scenario: Finished Run details is a single disclosure, flush surface, no production chip, frozen elapsed, top-aligned actions
    Given the team has a project "polish" from "acme/polish"
    And a server is connected
    And "polish" has two ready deployments of "main"
    When I open the project "polish" signed in as "octocat"
    And I open Run details on the newest deployment
    Then the live deploy timeline is on the newest deployment
    And the live deploy timeline lists the steps "Clone", "Build", "Health check", "Cutover"
    And the live deploy timeline has no nested Details toggle
    And the live deploy timeline has no production chip
    And the live deploy timeline omits a ticking elapsed timer
    And the live deploy timeline is a single flush hairline surface
    And Roll back on the newest deployment is top-aligned with the row header
    And Promote on the older deployment is top-aligned with the row header
    And the finished live deploy timeline fits without sideways scroll at 375, 390 and 1280 in light and dark

  Scenario: A provisioning server shows the live timeline
    Given the team has a Hetzner account in "nbg1"
    When I open the servers signed in as "octocat"
    And I make a server in hetzner
    Then the new server is listed as "provisioning", made in hetzner
    And the new server's row says "Made in Hetzner nbg1", and its id once
    And the live provision timeline is on the new server
    # The cloud create returns a machine id at once, so create is done and install is active (Step 2 of 4).
    And the live provision timeline on the new server says "Step 2 of 4"
    When I expand the live provision timeline on the new server
    Then the live provision timeline on the new server lists the steps "Create server, Install runtime, Connect edge, Ready"
    When the new server's agent calls in
    Then the new server's row says it is online, "Made in Hetzner" with no region, and shows no timeline

  Scenario: A connected server says what it waits for, and shows a timeline only while this page installs it
    Given the team connected the server "127.0.0.1" on port "1"
    And the page's timers run as the scenario says
    When I open the servers signed in as "octocat"
    Then no live run timeline is on that server
    And right under that server's name and host stands the command that adds its key, then its install button
    When 5 minutes pass before I install Weft on that server over SSH
    Then the live provision timeline on that server says "Step 1 of 3"
    And its timer counts from the press, not from when the server was connected
    When I expand the live provision timeline on that server
    Then the live provision timeline on that server lists the steps "Install runtime, Connect edge, Ready"
    And I am told why Weft could not install it
    And no live run timeline is on that server

  Scenario: Leaving the servers while Weft installs one, and coming back, still shows the install and then why it failed
    Given the team connected the server "127.0.0.1" on port "1"
    And the page's timers run as the scenario says
    When I open the servers signed in as "octocat"
    And I install Weft on that server over SSH
    And I go to the projects for 2 minutes and come back to the servers
    Then the live provision timeline on that server says "Step 1 of 3"
    And its timer counts the 2 minutes I was away
    And both ways to install that server wait for the one under way, "Install over SSH"
    When I go to the projects and Weft gives up before I come back to the servers
    Then I am told why Weft could not install it
    And no live run timeline is on that server

  Scenario: One install at a time: while Weft installs with the key, a password cannot be sent too
    Given the team connected the server "127.0.0.1" on port "1"
    When I open the servers signed in as "octocat"
    And I install Weft on that server over SSH
    And I open the password form for that server
    Then the live provision timeline on that server says "Step 1 of 3"
    And both ways to install that server wait for the one under way, "Install over SSH"
    And I am told why Weft could not install it
    And no live run timeline is on that server
    And either way to install that server can be pressed

  Scenario: One install at a time: while Weft installs with a password, the key cannot be tried too
    Given the team connected the server "127.0.0.1" on port "1"
    When I open the servers signed in as "octocat"
    And I install Weft on that server with a password, and Weft takes its time
    Then the live provision timeline on that server says "Step 1 of 3"
    And both ways to install that server wait for the one under way, "Install with the password"
    When I go to the projects and come back to the servers
    Then the live provision timeline on that server says "Step 1 of 3"
    And both ways to install that server wait for the one under way, "Install with the password"
    And I am told why Weft could not install it
    And no live run timeline is on that server
    And either way to install that server can be pressed

  Scenario: A connected server that waits for its key has nothing axe finds wrong, and nothing scrolls sideways
    Given the team connected the server "127.0.0.1" on port "1"
    When I open the servers signed in as "octocat"
    Then axe finds nothing wrong at desktop and phone widths
    And nothing scrolls sideways on a phone
    When I install Weft on that server over SSH
    Then the live provision timeline on that server says "Step 1 of 3"
    And axe finds nothing wrong at desktop and phone widths
    And nothing scrolls sideways on a phone

  Scenario: An online server does not show the live timeline
    Given the team has a project "steady" from "acme/steady"
    And "steady" has two ready deployments of "main"
    When I open the servers signed in as "octocat"
    Then the server "srv_browser" is "online", running "steady"
    And no live run timeline is on the server "srv_browser"

  Scenario: The live timeline does not scroll sideways at phone and desktop widths, in light and dark
    Given the team has a project "weave" from "acme/weave"
    And a server is connected
    And a server is building a deployment of "weave" that has printed "weft:progress step=clone done" then "weft:progress step=build sub=compiling"
    When I open the project "weave" signed in as "octocat"
    Then the live deploy timeline fits without sideways scroll at 375, 390, 414, 768 and 1280 in light and dark
