Feature: A server's SSH key, rotated, revoked, or stood in for by a password
  Weft reaches a server it did not make with a key of its own for that server, whose private half is sealed and
  never shown (decision 0016). One command rotates it: Weft adds a new key, checks the server honours it, and only
  then takes the old one off, so it never locks itself out. One command revokes it: Weft forgets the key and takes
  it off the server, and the server carries on over its agent's own connection. A server that lets its user in by
  password is installed with a one-time password, which Weft uses once to add its key and never keeps
  (decision 0070). Once the server's agent has called in with the server's own key after an install, Weft gives its
  SSH key up by itself, unless the team said, as it connected the server or installed it, that Weft keeps the key
  (decision 0251).

  Background:
    Given the control plane is running
    And I ran `weft servers connect 203.0.113.10 --user deploy`

  Scenario: Rotating the key puts a new one on the server and takes the old one off
    Given the server at 203.0.113.10 runs Ubuntu 24.04 and has Weft's key
    And deploy has a key of their own on the server at 203.0.113.10
    And I ran `weft servers install srv_1`
    When I run `weft servers rotate-key srv_1`
    Then the command succeeds
    And it prints "Rotated srv_1's SSH key"
    And the server at 203.0.113.10 lets in Weft's new key for srv_1 and no other of Weft's
    And the server at 203.0.113.10 still lets in deploy's own key

  Scenario: Weft reaches the server with the new key after a rotation
    Given the server at 203.0.113.10 runs Ubuntu 24.04 and has Weft's key
    And I ran `weft servers install srv_1`
    And I ran `weft servers rotate-key srv_1`
    When I run `weft servers install srv_1`
    Then the command succeeds
    And the server at 203.0.113.10 ran the install script as root, twice

  Scenario: A key the server no longer lets in is not rotated, and Weft says what to do
    Given the server at 203.0.113.10 runs Ubuntu 24.04 and has Weft's key
    And I ran `weft servers install srv_1`
    And the server at 203.0.113.10 no longer lets in Weft's key
    When I run `weft servers rotate-key srv_1`
    Then the command fails with exit code 6
    And it says "weft servers revoke-key srv_1"
    And Weft still holds the key it made for srv_1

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

  Scenario: A server Weft cannot reach has its key forgotten all the same
    Given the server at 203.0.113.10 runs Ubuntu 24.04 and has Weft's key
    And I ran `weft servers install srv_1`
    And the server at 203.0.113.10 presents another host key
    When I run `weft servers revoke-key srv_1`
    Then the command succeeds
    And it prints "weft@srv_1"
    And `weft servers list` shows srv_1 with no SSH key

  Scenario: Rotating a revoked key makes a new one to add by hand
    Given the server at 203.0.113.10 runs Ubuntu 24.04 and has Weft's key
    And I ran `weft servers install srv_1`
    And I ran `weft servers revoke-key srv_1`
    When I run `weft servers rotate-key srv_1`
    Then the command succeeds
    And it prints ">> ~/.ssh/authorized_keys"
    And the server at 203.0.113.10 lets in no key of Weft's

  Scenario: Removing a server whose key was revoked says what to run on it
    Given the server at 203.0.113.10 runs Ubuntu 24.04 and has Weft's key
    And I ran `weft servers install srv_1`
    And srv_1's agent has called in with 4096 MB
    And I ran `weft servers revoke-key srv_1`
    When I run `weft servers remove srv_1`
    Then the command succeeds
    And it prints "run `sudo weft-uninstall` on it"
    And the server at 203.0.113.10 never ran weft-uninstall

  Scenario: A team that says so as it connects a server has its key kept, and the list says it is
    Given I ran `weft servers connect 203.0.113.11 --user deploy --keep-key`
    And the server at 203.0.113.11 runs Ubuntu 24.04 and has Weft's key
    And I ran `weft servers install srv_2`
    And srv_2's agent has called in with 4096 MB
    When I run `weft servers list`
    Then the command succeeds
    And it prints "Weft holds an SSH key and keeps it: `weft servers revoke-key srv_2` takes it off"

  Scenario: A team that did not want a key kept can still say so as it installs
    Given a program connected 203.0.113.11 as deploy, saying that Weft need not keep its key
    And the server at 203.0.113.11 runs Ubuntu 24.04 and has Weft's key
    And I ran `weft servers install srv_2`
    And srv_2's agent has called in with 4096 MB
    When I run `weft servers list`
    Then it prints "Weft holds an SSH key: `weft servers revoke-key srv_2` takes it off"
    When I run `weft servers install srv_2 --keep-key`
    Then the command succeeds
    When I run `weft servers list`
    Then it prints "Weft holds an SSH key and keeps it: `weft servers revoke-key srv_2` takes it off"

  Scenario: Weft gives its key up once the installed server's agent has called in, and deploys go on
    Given the server at 203.0.113.10 runs Ubuntu 24.04 and has Weft's key
    And deploy has a key of their own on the server at 203.0.113.10
    When I run `weft servers install srv_1`
    Then the command succeeds
    And it prints "Weft gives up its SSH key to srv_1 once the server's agent has called in, within about a minute."
    And it prints "To give Weft a new one later: `weft servers rotate-key srv_1`."
    Given the agent asked for work as srv_1 with the key it was handed
    When Weft looks for SSH keys to give up
    Then the server at 203.0.113.10 lets in no key of Weft's
    And the server at 203.0.113.10 still lets in deploy's own key
    And `weft servers list` shows srv_1 with no SSH key
    When I run `weft activity`
    Then it prints "weft: gave up its SSH key to srv_1"
    And it prints "its agent has called in since the install; `weft servers rotate-key srv_1` makes a new one"
    And it prints "weft: began an SSH session on srv_1 to take the key"
    Given srv_1's agent has called in with 4096 MB
    And I ran `weft projects create shop --repo acme/shop`
    When I run `weft deploy shop`
    And srv_1 asks for work
    Then srv_1 is given the build of shop

  Scenario: Weft gives its key up after an install by the script too
    Given the server at 203.0.113.10 runs Ubuntu 24.04 and has Weft's key
    And deploy has a key of their own on the server at 203.0.113.10
    And I ran `weft servers install-script srv_1`
    And the agent of the printed install script asked for work as srv_1 with the key it was handed
    When Weft looks for SSH keys to give up
    Then the server at 203.0.113.10 lets in no key of Weft's
    And the server at 203.0.113.10 still lets in deploy's own key
    And `weft servers list` shows srv_1 with no SSH key

  Scenario: A key the team said to keep stays
    Given I ran `weft servers connect 203.0.113.11 --user deploy --keep-key`
    And the server at 203.0.113.11 runs Ubuntu 24.04 and has Weft's key
    When I run `weft servers install srv_2`
    Then it prints "Weft keeps its SSH key to srv_2. `weft servers revoke-key srv_2` takes it off."
    Given the agent asked for work as srv_2 with the key it was handed
    When Weft looks for SSH keys to give up
    Then the server at 203.0.113.11 lets in Weft's key for srv_2

  Scenario: Connecting a server says when Weft takes its key off again, and how to have it kept
    When I run `weft servers connect 203.0.113.11 --user deploy`
    Then it prints "Weft takes its key off srv_2 again once the server's agent has called in: `--keep-key` keeps it"
    When I run `weft servers connect 203.0.113.12 --user deploy --keep-key`
    Then it prints "Weft keeps its SSH key to srv_3. `weft servers revoke-key srv_3` takes it off."

  Scenario: Until the agent has called in the key stays, and installing again needs nothing new
    Given the server at 203.0.113.10 runs Ubuntu 24.04 and has Weft's key
    And I ran `weft servers install srv_1`
    When Weft looks for SSH keys to give up
    Then the server at 203.0.113.10 lets in Weft's key for srv_1
    When I run `weft servers install srv_1`
    Then the command succeeds

  Scenario: After an install that failed the key stays, and installing again needs nothing new
    Given the server at 203.0.113.10 runs Ubuntu 24.04 and has Weft's key, and its install outlasts Weft's wait
    When I run `weft servers install srv_1`
    Then the command fails with exit code 7
    Given the agent asked for work as srv_1 with the key it was handed
    When Weft looks for SSH keys to give up
    Then the server at 203.0.113.10 lets in Weft's key for srv_1
    Given an install on the server at 203.0.113.10 ends within Weft's wait again
    When I run `weft servers install srv_1`
    Then the command succeeds

  Scenario: A key made anew stays until the next install has worked and its agent has called in
    Given the server at 203.0.113.10 runs Ubuntu 24.04 and has Weft's key
    And I ran `weft servers install srv_1`
    And the agent asked for work as srv_1 with the key it was handed
    And Weft looked for SSH keys to give up
    And I ran `weft servers rotate-key srv_1`
    And the owner of the server at 203.0.113.10 added Weft's new key for srv_1
    When the server's agent asks for work as srv_1 again
    And Weft looks for SSH keys to give up
    Then the server at 203.0.113.10 lets in Weft's new key for srv_1 and no other of Weft's
    When I run `weft servers install srv_1`
    Then the command succeeds
    When the agent asks for work as srv_1 with the key it was handed
    And Weft looks for SSH keys to give up
    Then the server at 203.0.113.10 lets in no key of Weft's
    And `weft servers list` shows srv_1 with no SSH key

  Scenario: The key to a server Weft cannot reach is given up too, and the activity log names the line to remove
    Given the server at 203.0.113.10 runs Ubuntu 24.04 and has Weft's key
    And I ran `weft servers install srv_1`
    And the agent asked for work as srv_1 with the key it was handed
    And the server at 203.0.113.10 presents another host key
    When Weft looks for SSH keys to give up
    Then `weft servers list` shows srv_1 with no SSH key
    When I run `weft activity`
    Then it prints "weft: gave up its SSH key to srv_1"
    And it prints "remove this line from ~/.ssh/authorized_keys there, if it is there: ssh-ed25519 "

  Scenario: A one-time password installs Weft, which keeps its key and not the password
    Given the server at 203.0.113.10 runs Ubuntu 24.04 and lets deploy in with a password
    When I run `weft servers install srv_1 --password` with the password piped in
    Then the command succeeds
    And it prints "Installed Weft on srv_1"
    And the server at 203.0.113.10 lets in Weft's key for srv_1
    And nothing Weft shows holds the password

  Scenario: A password the server refuses installs nothing
    Given the server at 203.0.113.10 runs Ubuntu 24.04 and lets deploy in with a password
    When I run `weft servers install srv_1 --password` with "not-the-password" piped in
    Then the command fails with exit code 6
    And it says "refused the password"
    And the server at 203.0.113.10 never ran the install script

  Scenario: A password is never taken as an argument
    When I run `weft servers install srv_1 --password hunter2`
    Then the command fails with exit code 2
    And the server at 203.0.113.10 never ran the install script
