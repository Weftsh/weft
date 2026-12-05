Feature: A server's SSH key, rotated, revoked, or stood in for by a password
  Weft reaches a server it did not make with a key of its own for that server, whose private half is sealed and
  never shown (decision 0016). One command rotates it: Weft adds a new key, checks the server honours it, and only
  then takes the old one off, so it never locks itself out. One command revokes it: Weft forgets the key and takes
  it off the server, and the server carries on over its agent's own connection. A server that lets its user in by
  password is installed with a one-time password, which Weft uses once to add its key and never keeps
  (decision 0070).

  Background:
    Given the control plane is running
    And I ran `weft servers connect 203.0.113.10 --user deploy`

  @pending
  Scenario: Rotating the key puts a new one on the server and takes the old one off
    Given the server at 203.0.113.10 runs Ubuntu 24.04 and has Weft's key
    And deploy has a key of their own on the server at 203.0.113.10
    And I ran `weft servers install srv_1`
    When I run `weft servers rotate-key srv_1`
    Then the command succeeds
    And it prints "Rotated srv_1's SSH key"
    And the server at 203.0.113.10 lets in Weft's new key for srv_1 and no other of Weft's
    And the server at 203.0.113.10 still lets in deploy's own key

  @pending
  Scenario: Weft reaches the server with the new key after a rotation
    Given the server at 203.0.113.10 runs Ubuntu 24.04 and has Weft's key
    And I ran `weft servers install srv_1`
    And I ran `weft servers rotate-key srv_1`
    When I run `weft servers install srv_1`
    Then the command succeeds
    And the server at 203.0.113.10 ran the install script as root, twice

  @pending
  Scenario: A key the server no longer lets in is not rotated, and Weft says what to do
    Given the server at 203.0.113.10 runs Ubuntu 24.04 and has Weft's key
    And I ran `weft servers install srv_1`
    And the server at 203.0.113.10 no longer lets in Weft's key
    When I run `weft servers rotate-key srv_1`
    Then the command fails with exit code 6
    And it says "weft servers revoke-key srv_1"
    And Weft still holds the key it made for srv_1

  @pending
  Scenario: Revoking the SSH key after install leaves deploys working over the agent connection
    Given the server at 203.0.113.10 runs Ubuntu 24.04 and has Weft's key
    And deploy has a key of their own on the server at 203.0.113.10
    And I ran `weft servers install srv_1`
    And srv_1's agent has called in with 4096 MB
    And I ran `weft projects create shop --repo acme/shop`
    When I run `weft servers revoke-key srv_1`
    Then the command succeeds
    And it prints "Weft holds no SSH key for srv_1 now"
    And the server at 203.0.113.10 lets in no key of Weft's
    And the server at 203.0.113.10 still lets in deploy's own key
    When I run `weft deploy shop`
    And srv_1 asks for work
    Then srv_1 is given the build of shop

  @pending
  Scenario: A server Weft cannot reach has its key forgotten all the same
    Given the server at 203.0.113.10 runs Ubuntu 24.04 and has Weft's key
    And I ran `weft servers install srv_1`
    And the server at 203.0.113.10 presents another host key
    When I run `weft servers revoke-key srv_1`
    Then the command succeeds
    And it prints "weft@srv_1"
    And `weft servers list` shows srv_1 with no SSH key

  @pending
  Scenario: Rotating a revoked key makes a new one to add by hand
    Given the server at 203.0.113.10 runs Ubuntu 24.04 and has Weft's key
    And I ran `weft servers install srv_1`
    And I ran `weft servers revoke-key srv_1`
    When I run `weft servers rotate-key srv_1`
    Then the command succeeds
    And it prints ">> ~/.ssh/authorized_keys"
    And the server at 203.0.113.10 lets in no key of Weft's

  @pending
  Scenario: Removing a server whose key was revoked says what to run on it
    Given the server at 203.0.113.10 runs Ubuntu 24.04 and has Weft's key
    And I ran `weft servers install srv_1`
    And I ran `weft servers revoke-key srv_1`
    When I run `weft servers remove srv_1`
    Then the command succeeds
    And it prints "run `sudo weft-uninstall` on it"
    And the server at 203.0.113.10 never ran weft-uninstall

  @pending
  Scenario: A one-time password installs Weft, which keeps its key and not the password
    Given the server at 203.0.113.10 runs Ubuntu 24.04 and lets deploy in with a password
    When I run `weft servers install srv_1 --password` with the password piped in
    Then the command succeeds
    And it prints "Installed Weft on srv_1"
    And the server at 203.0.113.10 lets in Weft's key for srv_1
    And nothing Weft shows holds the password

  @pending
  Scenario: A password the server refuses installs nothing
    Given the server at 203.0.113.10 runs Ubuntu 24.04 and lets deploy in with a password
    When I run `weft servers install srv_1 --password` with "not-the-password" piped in
    Then the command fails with exit code 6
    And it says "refused the password"
    And the server at 203.0.113.10 never ran the install script

  @pending
  Scenario: A password is never taken as an argument
    When I run `weft servers install srv_1 --password hunter2`
    Then the command fails with exit code 2
    And the server at 203.0.113.10 never ran the install script
