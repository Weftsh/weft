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
    Given a server "srv_tiny" with 100 MB has called in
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

  Scenario: What is true of every server is said once under the list, and no row's Remove is louder than what it is for
    Given a server "srv_first" with 512 MB has called in
    And the server "srv_first" reports 2 pending security updates and reboot required
    And a server "srv_second" with 512 MB has called in
    And the server "srv_second" reports 1 pending security updates and reboot required
    When I open the servers signed in as "octocat"
    Then what the hygiene checks are worth is said once, under the list
    And "Remove srv_first" is a quiet button

  Scenario: A member narrows what a server takes
    Given a server "srv_spare" with 256 MB has called in
    When I open the servers signed in as "octocat"
    And I set "srv_spare" to take only "Previews" and "Builds"
    Then I see "Saved: srv_spare takes previews and builds."
    And the API says "srv_spare" takes "build, preview"

  Scenario: While what a server takes is open, the button that folds it away is named by the word it shows
    Given a server "srv_unfolded" with 64 MB has called in
    When I open the servers signed in as "octocat"
    And I open what "srv_unfolded" takes
    Then axe finds nothing wrong at desktop and phone widths
    When I press "Done changing what srv_unfolded takes"
    Then what "srv_unfolded" takes is folded away again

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

  Scenario: What removing a server says is a line for each thing left to do by hand
    Given a server "srv_steps" with 256 MB has called in
    And removing "srv_steps" leaves the bucket's key "AKIAACME" to rotate, and "shop.example" to point at "203.0.113.2"
    When I open the servers signed in as "octocat"
    And I start removing "srv_steps"
    And I type "srv_steps" and remove it
    Then the page says these, each on a line of its own, at desktop and phone widths:
      | Removed srv_steps: its agent is answered no more. |
      | Weft could not take itself off srv_steps (Weft holds no SSH key for it): run sudo weft-uninstall on it to stop its agent, router and apps and remove what they kept. |
      | srv_steps could read the key AKIAACME: make a new one, then delete it. |
      | shop.example still pointed at srv_steps: point its A record at 203.0.113.2. |
    And nothing scrolls sideways on a phone

  Scenario: A member drains a server after typing its id, and both servers' rows name the move as it goes
    Given "dr" runs on the server "srv_drained", which has more room than any other
    When I open the servers signed in as "octocat"
    Then the server "srv_drained" is "online", running "dr"
    And axe finds nothing wrong at desktop and phone widths
    When I start draining "srv_drained"
    Then the drain dialog names "dr" as an app that will move
    And draining stays shut until "srv_drained" is typed
    When I type "srv_drained" and drain it
    Then I see "Moving dr from srv_drained to srv_browser."
    And the API lists "srv_drained" as "draining"
    And the servers "srv_drained" and "srv_browser" each say "Moving dr from srv_drained to srv_browser: srv_browser is getting its build."
    When the test server says it staged "dr", "srv_drained" that it stopped it, and the test server that it runs it
    Then the servers "srv_drained" and "srv_browser" each say "Moving dr from srv_drained to srv_browser: srv_drained forwards its requests until its names point at srv_browser."
    And the server "srv_drained" runs nothing, and says nothing of what it takes

  Scenario: What a drain says is a line for the move, one for the services that stay, and one for each record to change
    Given "dr" runs on the server "srv_lines", which has more room than any other
    And the team has a project "dr" with the domain "dr.example"
    And the team has a project "dr" with the domain "shop.example"
    And a drain of "srv_lines" leaves the service "shop-db" on it
    When I open the servers signed in as "octocat"
    And I start draining "srv_lines"
    And I type "srv_lines" and drain it
    Then the page says these, each on a line of its own, at desktop and phone widths:
      | Moving dr from srv_lines to srv_browser. |
      | shop-db stays on srv_lines and goes on running: a service does not move. To have it on another server, back it up, delete it once the backup is complete, then provision it there, restore the backup and link it to its apps again. |
      | Point dr.example's A record at srv_browser's address, 203.0.113.20. |
      | Point shop.example's A record at srv_browser's address, 203.0.113.20. |
    And nothing scrolls sideways on a phone

  Scenario: A drain is refused in its dialog while an app's only build is on the server
    Given the team has no bucket
    And "foldered" runs on the server "srv_foldered", deployed from a folder
    When I open the servers signed in as "octocat"
    And I start draining "srv_foldered"
    Then the drain dialog says "Weft refuses when an app was deployed from a folder and your team's bucket does not hold its build, or when its next app fits on no other server."
    When I type "srv_foldered" and drain it, which is refused
    Then the drain dialog's refusal says "no other server can get the build of foldered's production, which was deployed from a folder (connect a bucket with weft storage connect and deploy it again, or deploy it from its repository): srv_foldered keeps its apps"
    And the dialog holds its words and its buttons, on a phone and on a desktop
    And the API lists "srv_foldered" as "online"

  Scenario: A member stops a drain with one press, and the server takes apps again
    Given a server "srv_undrained" with 64 MB has called in
    And the team drained "srv_undrained"
    When I open the servers signed in as "octocat"
    Then the server "srv_undrained" is "draining"
    When I stop draining "srv_undrained"
    Then I see "srv_undrained takes apps again. The apps already moved off it stay moved."
    And the API lists "srv_undrained" as "online"
    And the server "srv_undrained" is "online"

  Scenario: While a drain is being stopped, its button is named by the words it shows
    Given a server "srv_drainless" with 64 MB has called in
    And the team drained "srv_drainless"
    When I open the servers signed in as "octocat"
    And I press "Stop draining" on "srv_drainless", and Weft takes its time
    Then the button says "Stopping…" while Weft works
    And axe finds nothing wrong at desktop and phone widths
    And the name of the button that says "Stopping…" holds "srv_drainless" too
    When Weft answers
    Then I see "srv_drainless takes apps again. The apps already moved off it stay moved."

  Scenario: Diagnose saves what Weft knows of a server as a file for support, with nothing secret in it
    Given a server "srv_diagnosed" with 256 MB has called in
    When I open the servers signed in as "octocat"
    And I diagnose "srv_diagnosed"
    Then a file named for "srv_diagnosed" and the day is saved, holding the API's diagnosis of it and no token
    And the server "srv_diagnosed" says the file was saved, to send to support, and that nothing in it is secret

  Scenario: While a server is diagnosed, its button is named by the words it shows
    Given a server "srv_examined" with 64 MB has called in
    When I open the servers signed in as "octocat"
    And I press "Diagnose" on "srv_examined", and Weft takes its time
    Then the button says "Diagnosing…" while Weft works
    And axe finds nothing wrong at desktop and phone widths
    And the name of the button that says "Diagnosing…" holds "srv_examined" too
    When Weft answers
    Then the server "srv_examined" says the file was saved, to send to support, and that nothing in it is secret

  Scenario: A list slower than the page reads it again is shown when it comes, and the page says why it waits
    Given a server "srv_late" with 256 MB has called in
    And the page's timers run as the scenario says
    And the "servers list" is slow to come
    When I open the servers signed in as "octocat", and they are still coming
    And 9 seconds pass
    Then I do not see "The control plane is slow to answer"
    When 2 seconds pass
    Then I see "The control plane is slow to answer"
    And I see "Loading servers…"
    And the page has asked for the "servers list" once
    When the "servers list" comes
    Then the server "srv_late" is "online"
    And I do not see "The control plane is slow to answer"

  Scenario: A list refused after longer than the page waits before it reads again shows why
    Given the page's timers run as the scenario says
    And the "servers list" is slow to come
    When I open the servers signed in as "octocat", and they are still coming
    And 11 seconds pass
    And the "servers list" is refused, saying "the database did not answer"
    Then I see "the database did not answer"
    And I do not see "Loading servers…"

  Scenario: A refusal that holds a long word wraps on a phone, and leaves "Add a server" in reach
    Given the page's timers run as the scenario says
    When I open the servers signed in as "octocat"
    Given the "servers list" is slow to come
    When 6 seconds pass
    And the "servers list" is refused, saying a word of 200 characters
    Then I see the word of 200 characters
    And nothing scrolls sideways on a phone
    And the button "Add a server" is in view

  Scenario: A list that stops coming stays, and says that it is old and since when, until one comes
    Given a server "srv_stale" with 256 MB has called in
    And the team connected the server "203.0.113.12"
    And the page's timers run as the scenario says
    When I open the servers signed in as "octocat"
    Then I am not told "This list is" old
    And the server "srv_stale" says how long ago it "last called"
    And that server says how long ago it "connected"
    # Only a server at work has a timer: this one from the press of the button.
    When I install Weft on that server over SSH
    Given the "servers list" is slow to come
    When 6 seconds pass
    And the page asks for the "servers list"
    And 11 seconds pass
    Then I see "The control plane is slow to answer"
    And I am told "This list is" old, and when it was last read
    And the server "srv_stale" is "online"
    And the server "srv_stale" says at what time it "last called", however long no list comes
    And that server says at what time it "connected", however long no list comes, and its timer stands still
    When the "servers list" is refused, saying "the database did not answer"
    Then I see "the database did not answer"
    And I am told "This list is" old, and when it was last read
    And the server "srv_stale" is "online"
    And the page never had two of the "servers list" on their way
    When the "servers list" comes
    Then I am not told "This list is" old
    And I do not see "the database did not answer"
    And the server "srv_stale" is "online"
    And the server "srv_stale" says how long ago it "last called"
    And that server says how long ago it "connected"

  Scenario: A list with no server in it says it is old too
    Given the team has no server
    And the page's timers run as the scenario says
    When I open the servers signed in as "octocat"
    Then I see "No servers yet"
    Given the "servers list" is slow to come
    When 6 seconds pass
    And the "servers list" is refused, saying "the database did not answer"
    Then I see "the database did not answer"
    And I am told "This list is" old, and when it was last read
    And I see "No servers yet"

  Scenario: One reason why neither the servers nor the cloud accounts can be read is said once
    Given the page's timers run as the scenario says
    When I open the servers signed in as "octocat"
    Given the "servers list" is slow to come
    And the "cloud accounts" are slow to come
    When 6 seconds pass
    And the "servers list" is refused, saying "the database did not answer"
    And the "cloud accounts" are refused, saying "the database did not answer"
    Then "the database did not answer" is on the page once

  Scenario: One reason why nothing on the page can be read is said once, over the servers
    Given the page's timers run as the scenario says
    When I open the servers signed in as "octocat"
    Given the "servers list" is slow to come
    And the team has a cloud account whose edge address is "203.0.113.51", both slow to come
    When 6 seconds pass
    And the "servers list" comes
    And the "cloud accounts" come
    And the "edge address" comes
    Then the edge address is "203.0.113.51"
    Given the "servers list" is slow to come
    And the "cloud accounts" are slow to come
    And the "edge address" is slow to come
    When 6 seconds pass
    And the "servers list" is refused, saying "the database did not answer"
    And the "cloud accounts" are refused, saying "the database did not answer"
    And the "edge address" is refused, saying "the database did not answer"
    Then "the database did not answer" is on the page once
    And I am told "This list is" old, and when it was last read
    And the edge address is "203.0.113.51"

  Scenario: A list that never comes is given up on after a minute, and asked for again
    Given a server "srv_hung" with 256 MB has called in
    And the page's timers run as the scenario says
    When I open the servers signed in as "octocat"
    Given the "servers list" is slow to come
    When 6 seconds pass
    And the page asks for the "servers list"
    And 50 seconds pass
    Then I see "The control plane is slow to answer"
    And the page has asked for the "servers list" once
    When 11 seconds pass
    Then I see "the control plane did not answer"
    And the server "srv_hung" is "online"
    When the "servers list" comes
    Then I am not told "This list is" old
    And the server "srv_hung" is "online"
    And the page never had two of the "servers list" on their way

  Scenario: A page opened again on the list it had says that it is old when the next is late
    Given a server "srv_kept" with 256 MB has called in
    And the page's timers run as the scenario says
    When I open the servers signed in as "octocat"
    Given the "servers list" is slow to come
    # Back within a second of the last answer being asked for, the page takes that one as it is.
    When 2 seconds pass
    And I go to the projects and back to the servers
    Then the server "srv_kept" is "online"
    When the page asks for the "servers list"
    And 11 seconds pass
    Then I am told "This list is" old, and when it was last read
    And the server "srv_kept" is "online"

  Scenario: A change made while the list is on its way reads it afresh
    Given a server "srv_changed" with 256 MB has called in
    And the page's timers run as the scenario says
    When I open the servers signed in as "octocat"
    Given the "servers list" is slow to come
    When 6 seconds pass
    And the page asks for the "servers list"
    And I set "srv_changed" to take only "Previews" and "Builds"
    Then the page asks for the "servers list" afresh, beside the one on its way

  Scenario: The cloud accounts and the edge address are asked for one at a time, and stay when they stop coming
    Given the page's timers run as the scenario says
    When I open the servers signed in as "octocat"
    Given the team has a cloud account whose edge address is "203.0.113.50", both slow to come
    When 6 seconds pass
    And the page asks for the "edge address"
    And 21 seconds pass
    Then the page has asked for the "cloud accounts" once
    And the page has asked for the "edge address" once
    When the "cloud accounts" come
    And the "edge address" comes
    Then the edge address is "203.0.113.50"
    Given the "cloud accounts" are slow to come
    And the "edge address" is slow to come
    When 6 seconds pass
    And the "cloud accounts" are refused, saying "the accounts did not answer"
    And the "edge address" is refused, saying "the edge did not answer"
    Then I see "the accounts did not answer"
    And I see "the edge did not answer"
    And I am told "The edge address is" old
    And I am told "These accounts are" old, and when it was last read
    And "the control plane did not answer" is on the page once
    When the "cloud accounts" come
    Then I am told "The edge address is" old, and when it was last read
    And the edge address is "203.0.113.50"
    And axe finds nothing wrong at desktop and phone widths
    And nothing scrolls sideways on a phone

  Scenario: The servers page has nothing axe finds wrong, and nothing scrolls sideways on a phone
    Given the team connected the server "203.0.113.10"
    When I open the servers signed in as "octocat"
    Then axe finds nothing wrong at desktop and phone widths
    And nothing scrolls sideways on a phone
