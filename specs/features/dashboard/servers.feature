@browser
Feature: The dashboard: a team's servers
  Weft runs a team's apps on servers the team brings, and those servers are the team's alone. From the servers
  page a member connects one over SSH, adds the key Weft made for it, and installs Weft on it, as `weft servers
  connect` and `weft servers install` do; then sees each server's state, the apps placed on it and how many of them
  run or sleep, how much of its memory they set aside and how many more fit (and when none does, the first thing to
  know when a deploy waits for a server, decision 0097), Server Hygiene & Patch Status when the agent reported it
  (decision 0212; you own your server's security),
  and what it takes, and narrows that as `weft servers label` does; drains one, its apps moving to the team's other
  servers as each row says, as `weft servers drain` does, and stops the drain, as `weft servers undrain` does;
  saves what Weft knows of one as a file to send to support, as `weft servers diagnose` does; and removes one, as
  `weft servers remove` does.

  Background:
    Given octocat is a member of the team

  Scenario: Connecting a server lists it as not installed, with the command that adds the key Weft made for it, once
    When I open the servers signed in as "octocat"
    And I connect the server "203.0.113.7" as "deploy" on port "2222"
    Then the "Connect a server" form closes, saying "Add Weft's key to it, then install Weft, from its row below."
    And the server at "deploy@203.0.113.7" is listed as "not installed", with the command that adds its key
    And the command that adds Weft's key over "ssh -p 2222 deploy@203.0.113.7" is on the page once

  Scenario: The command that adds the key is copied with one press
    Given the team connected the server "203.0.113.8"
    When I open the servers signed in as "octocat"
    And I copy the command that adds that server's key
    Then the clipboard holds the command the API gives for that server

  Scenario: The command that installs a server is shown only when asked for, and the page holds no install key
    Given the team connected the server "203.0.113.9"
    When I open the servers signed in as "octocat"
    Then the page does not show the command that installs that server
    When I ask for the command that installs that server
    Then the command installs that server over "ssh root@203.0.113.9 bash"
    And above it I read "Or run this where you ran `weft login`. It installs Weft over your own SSH.", with "weft login" as code
    And the page holds no install key
    And a token of my own is given that server's install script by the API

  Scenario: The command that installs a server signs in as the server's own user, on its own port
    Given the team connected the server "203.0.113.9" as "deploy" on port "2222"
    When I open the servers signed in as "octocat"
    And I ask for the command that installs that server
    Then the command installs that server over "ssh -p 2222 deploy@203.0.113.9 sudo -n bash"
    And the page holds no install key

  Scenario: Installing on a server Weft cannot reach says it is trying, then why, and the server stays not installed
    Given the team connected the server "127.0.0.1" on port "1"
    When I open the servers signed in as "octocat"
    And I install Weft on that server over SSH
    Then its install button says "Installing…" while Weft tries, and cannot be pressed again
    And I am told why Weft could not install it
    And that server is still "not installed"
    When I ask for the command that installs that server
    Then I am still told why Weft could not install it

  Scenario: A server whose agent calls in shows as online, with the apps on it and its memory
    Given the team has a project "boxes" from "acme/boxes"
    And "boxes" has two ready deployments of "main"
    When I open the servers signed in as "octocat"
    Then the server "srv_browser" is "online", running "boxes"
    And the server "srv_browser" shows how much of its 65,536 MB its apps set aside

  Scenario: A server with no room for another app says new apps wait for another one
    Given a server "srv_tiny" with 128 MB has called in
    When I open the servers signed in as "octocat"
    Then the server "srv_tiny" says "full: new apps wait for another server"

  Scenario: A server says how many of its apps run and sleep, and how many more fit
    Given the team has a project "dozes" from "acme/dozes"
    And "dozes" has two ready deployments of "main"
    And the server says the newest deployment of "dozes" was last opened 4 minutes ago and freezes after 15, and the one before it is frozen
    When I open the servers signed in as "octocat"
    Then the server "srv_browser" says "1 idle, 1 frozen"
    And the server "srv_browser" says how many more productions and projects' previews fit

  Scenario: A server shows Server Hygiene & Patch Status when its agent reports posture
    Given a server "srv_hygiene" with 512 MB has called in
    And the server "srv_hygiene" reports 2 pending security updates and reboot required
    When I open the servers signed in as "octocat"
    Then the server "srv_hygiene" shows Server Hygiene & Patch Status needing attention

  Scenario: A member narrows what a server takes
    Given a server "srv_spare" with 256 MB has called in
    When I open the servers signed in as "octocat"
    And I set "srv_spare" to take only "Previews" and "Builds"
    Then I see "Saved: srv_spare takes previews and builds."
    And the API says "srv_spare" takes "build, preview"

  Scenario: A server must take something
    Given a server "srv_spare" with 256 MB has called in
    When I open the servers signed in as "octocat"
    And I set "srv_spare" to take nothing
    Then I see "say what the server takes: prod, preview and build apps, or some of them"

  Scenario: A member removes a server after typing its id, and is told what is left to run on it
    Given a server "srv_gone" with 256 MB has called in
    When I open the servers signed in as "octocat"
    And I start removing "srv_gone"
    Then the remove dialog says Weft leaves the machine and only takes itself off
    And removing stays shut until "srv_gone" is typed
    When I type "srv_gone" and remove it
    Then I see "Removed srv_gone: its agent is answered no more."
    And what removing it said shows "sudo weft-uninstall" as code, as the API wrote it between backticks
    And the server "srv_gone" is no longer listed
    And the API lists "srv_gone" as "removed"

  Scenario: A member drains a server after typing its id, and both servers' rows name the move as it goes
    Given "drains" runs on the server "srv_drained", which has more room than any other
    When I open the servers signed in as "octocat"
    Then the server "srv_drained" is "online", running "drains"
    When I start draining "srv_drained"
    Then the drain dialog names "drains" as an app that will move
    And draining stays shut until "srv_drained" is typed
    When I type "srv_drained" and drain it
    Then I see "Moving drains from srv_drained to srv_browser."
    And the API lists "srv_drained" as "draining"
    And the servers "srv_drained" and "srv_browser" each say "Moving drains from srv_drained to srv_browser: srv_browser is getting its build."
    When the test server says it staged "drains", "srv_drained" that it stopped it, and the test server that it runs it
    Then the servers "srv_drained" and "srv_browser" each say "Moving drains from srv_drained to srv_browser: srv_drained forwards its requests until its names point at srv_browser."
    And the server "srv_drained" runs nothing, and says nothing of what it takes

  Scenario: A member stops a drain with one press, and the server takes apps again
    Given a server "srv_undrained" with 64 MB has called in
    And the team drained "srv_undrained"
    When I open the servers signed in as "octocat"
    Then the server "srv_undrained" is "draining"
    When I stop draining "srv_undrained"
    Then I see "srv_undrained takes apps again. The apps already moved off it stay moved."
    And the API lists "srv_undrained" as "online"
    And the server "srv_undrained" is "online"

  Scenario: Diagnose saves what Weft knows of a server as a file for support, with nothing secret in it
    Given a server "srv_diagnosed" with 256 MB has called in
    When I open the servers signed in as "octocat"
    And I diagnose "srv_diagnosed"
    Then a file named for "srv_diagnosed" and the day is saved, holding the API's diagnosis of it and no token
    And the server "srv_diagnosed" says the file was saved, to send to support, and that nothing in it is secret

  Scenario: The servers page has nothing axe finds wrong, and nothing scrolls sideways on a phone
    Given the team connected the server "203.0.113.10"
    When I open the servers signed in as "octocat"
    Then axe finds nothing wrong at desktop and phone widths
    And nothing scrolls sideways on a phone
