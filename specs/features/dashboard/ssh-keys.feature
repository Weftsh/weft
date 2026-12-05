@browser
Feature: The dashboard: the SSH key Weft holds for a server
  Weft reaches a server connected over SSH with a key of its own (decision 0070). From the server's row a member
  rotates that key with one press, as `weft servers rotate-key` does, or revokes it with one, as `weft servers
  revoke-key` does; and installs Weft by signing in once with a password in place of adding the key by hand, as
  `weft servers install --password` does. Nothing listens at 127.0.0.1 port 1, so Weft cannot reach these servers:
  these scenarios hold what the page says then, which is when it matters most. ssh-keys.feature holds the rest.

  Background:
    Given octocat is a member of the team

  Scenario: Rotating the key of a server Weft cannot reach says why, and Weft keeps the key it holds
    Given the team connected the server "127.0.0.1" on port "1", and its agent has called in
    When I open the servers signed in as "octocat"
    Then that server says "Reached over SSH with a key of Weft's own"
    When I rotate that server's SSH key
    Then I am told Weft could not reach that server
    And the API says that server's SSH key is "held"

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

  Scenario: The SSH key controls have nothing axe finds wrong, and nothing scrolls sideways on a phone
    Given the team connected the server "127.0.0.1" on port "1", and its agent has called in
    And the team connected the server "203.0.113.11"
    When I open the servers signed in as "octocat"
    And I open the password form for that server
    Then axe finds nothing wrong at desktop and phone widths
    And nothing scrolls sideways on a phone
