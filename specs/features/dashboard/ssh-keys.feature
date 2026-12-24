@browser
Feature: The dashboard: the SSH key Weft holds for a server
  Weft reaches a server connected over SSH with a key of its own (decision 0070). From the server's row a member
  rotates that key with one press, as `weft servers rotate-key` does, or revokes it after typing the server's id, as
  `weft servers revoke-key` does; and installs Weft by signing in once with a password in place of adding the key by
  hand, as `weft servers install --password` does. As they connect a server they say whether Weft keeps its key after
  the install (decision 0251), and the row says when it does. Nothing listens at 127.0.0.1 port 1, so Weft cannot reach these
  servers: these scenarios hold what the page says then, which is when it matters most.

  Background:
    Given octocat is a member of the team

  Scenario: A server connected with the box ticked has its key kept, and its row says so
    When I open the servers signed in as "octocat"
    And I fill in the server "127.0.0.1" on port "1", and tick "Keep Weft's SSH key after the install"
    And I connect that server
    Then the "Connect a server" form closes, saying "Add Weft's key to it, then install Weft, from its row below."
    And the API says Weft keeps that server's SSH key
    When that server's agent calls in, and I load the servers again
    Then that server says "Weft holds an SSH key of its own for it, and keeps it"
    And I can rotate or revoke that server's SSH key

  Scenario: The box is not ticked at the start, and a server connected so has its key held and not kept
    When I open the servers signed in as "octocat"
    And I fill in the server "127.0.0.1" on port "1", and leave "Keep Weft's SSH key after the install" as it is
    And I connect that server
    Then the "Connect a server" form closes, saying "Add Weft's key to it, then install Weft, from its row below."
    And the API says Weft does not keep that server's SSH key
    When that server's agent calls in, and I load the servers again
    Then that server says "Weft holds an SSH key of its own for it"
    And that server does not say "and keeps it"
    And I can rotate or revoke that server's SSH key

  Scenario: A server connected without a word about its key shows as held and not kept
    Given the team connected the server "127.0.0.1" on port "1", and its agent has called in
    When I open the servers signed in as "octocat"
    Then that server says "Weft holds an SSH key of its own for it"
    And that server does not say "and keeps it"
    And I can rotate or revoke that server's SSH key

  Scenario: A refused connect says why, and the box stays as it was chosen
    When I open the servers signed in as "octocat"
    And I fill in the server "not a host" on port "22", and tick "Keep Weft's SSH key after the install"
    And I connect that server
    Then the "Connect a server" form is still open, and says why
    And "Keep Weft's SSH key after the install" is still ticked

  Scenario: A third server that waits for the plan leaves the box as it was chosen
    When I open the servers where the control plane bills, signed in as "plan-keeps-key"
    And I connect the server "203.0.113.41" as "root" on port "22"
    And the "Connect a server" form closes, saying "Add Weft's key to it, then install Weft, from its row below."
    And I connect the server "203.0.113.42" as "root" on port "22"
    And the "Connect a server" form closes, saying "Add Weft's key to it, then install Weft, from its row below."
    And I fill in the server "203.0.113.43" on port "22", and tick "Keep Weft's SSH key after the install"
    And I connect that server
    Then I see "A third server needs a plan: $5 a month with 2 servers, $3 for each after"
    And "Keep Weft's SSH key after the install" is still ticked

  Scenario: Rotating the key of a server Weft cannot reach says why, and Weft keeps the key it holds
    Given the team connected the server "127.0.0.1" on port "1", and its agent has called in
    When I open the servers signed in as "octocat"
    Then that server says "Weft holds an SSH key of its own for it"
    When I rotate that server's SSH key
    Then I am told Weft could not reach that server
    And the API says that server's SSH key is "held"

  Scenario: While a key is rotated, its button is named by the words it shows
    Given the team connected the server "127.0.0.1" on port "1", and its agent has called in
    When I open the servers signed in as "octocat"
    And I press "Rotate key" on that server, and Weft takes its time
    Then the button says "Working…" while Weft works
    And axe finds nothing wrong at desktop and phone widths
    And the name of the button that says "Working…" holds that server's id too
    When Weft answers
    Then I am told Weft could not reach that server

  Scenario: Revoking the key of a server Weft cannot reach forgets it, and shows the line to take off the server by hand
    Given the team connected the server "127.0.0.1" on port "1", and its agent has called in
    When I open the servers signed in as "octocat"
    And I revoke that server's SSH key
    Then I am told Weft holds no SSH key for that server now
    And I see the line to remove from that server's authorized_keys, as a command to copy
    And the API says that server's SSH key is "revoked"
    And that server says "Weft holds no SSH key for it"

  Scenario: Making a new key after a revoke gives the command that adds it to the server
    Given the team connected the server "127.0.0.1" on port "1", and its agent has called in
    And the team revoked that server's SSH key
    When I open the servers signed in as "octocat"
    Then that server says "Weft holds no SSH key for it"
    When I make a new SSH key for that server
    Then I see the command that adds that server's new key
    And the API says that server's SSH key is "held"

  Scenario: Installing with a password Weft cannot use empties the field at once, says why, and keeps the password nowhere
    Given the team connected the server "127.0.0.1" on port "1"
    When I open the servers signed in as "octocat"
    And I install Weft on that server with the password "correct horse battery staple"
    Then I am told why Weft could not install it
    And no field on the page holds "correct horse battery staple"
    And nothing on the page says "correct horse battery staple"
    And that server is still "not installed"

  Scenario: An install that worked says what becomes of Weft's key, with the command set as code
    Given the team connected the server "127.0.0.1" on port "1"
    When I open the servers signed in as "octocat"
    And I install Weft on that server over SSH, and it works
    Then that server says "Weft gives up its SSH key to"
    And that server's command "weft servers rotate-key" is set as code, with no backticks around it

  Scenario: The SSH key controls have nothing axe finds wrong, and nothing scrolls sideways on a phone
    Given the team connected the server "127.0.0.1" on port "1", and its agent has called in
    And the team connected the server "203.0.113.11"
    When I open the servers signed in as "octocat"
    And I open the password form for that server
    Then axe finds nothing wrong at desktop and phone widths
    And nothing scrolls sideways on a phone

  Scenario: The form's box for the key has nothing axe finds wrong, and nothing scrolls sideways on a phone
    When I open the servers signed in as "octocat"
    And I fill in the server "127.0.0.1" on port "1", and tick "Keep Weft's SSH key after the install"
    Then axe finds nothing wrong at desktop and phone widths
    And nothing scrolls sideways on a phone
