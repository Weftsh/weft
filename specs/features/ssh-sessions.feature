Feature: Every SSH session in the activity log
  After install, routine work goes over the agent's own connection out to the control plane. The few times Weft
  opens SSH on a server (to install Weft, to rotate or revoke its key, to take itself off), the session is in the
  team's activity log under whoever asked: as it begins, with the server, the user and address Weft signs in as,
  whether with its key or a one-time password, and what the session is for; and as it ends, with how it went. What
  Weft hands the server is never written down, and a session the log cannot take is never opened (decision 0016).

  Background:
    Given the control plane is running
    And I ran `weft servers connect 203.0.113.10 --user deploy`

  Scenario: An install's sessions are written down as they begin and as they end
    Given the server at 203.0.113.10 runs Ubuntu 24.04 and has Weft's key
    And I ran `weft servers install srv_1`
    When I run `weft activity`
    Then it prints "the operator's token: began an SSH session on srv_1 to read what the server runs, as deploy@203.0.113.10:22 with Weft's key"
    And it prints "the operator's token: ended an SSH session on srv_1 to read what the server runs: it exited 0"
    And it prints "the operator's token: began an SSH session on srv_1 to run Weft's install script, as deploy@203.0.113.10:22 with Weft's key"
    And it prints "the operator's token: ended an SSH session on srv_1 to run Weft's install script: it exited 0"
    And it prints "while installing Weft"
    And nothing the install script was handed is in the activity log

  Scenario: A session the server refuses is written down with why
    Given the server at 203.0.113.10 runs Ubuntu 24.04
    When I run `weft servers install srv_1`
    And I run `weft activity`
    Then it prints "ended an SSH session on srv_1 to read what the server runs: the server did not accept Weft's key"

  Scenario: A one-time password is named, and never written down
    Given the server at 203.0.113.10 runs Ubuntu 24.04 and lets deploy in with a password
    When I run `weft servers install srv_1 --password` with the password piped in
    And I run `weft activity`
    Then it prints "to deploy's authorized_keys, as deploy@203.0.113.10:22 with a one-time password"
    And nothing Weft shows holds the password

  Scenario: A key rotation writes down each key it adds and takes away
    Given the server at 203.0.113.10 runs Ubuntu 24.04 and has Weft's key
    And I ran `weft servers install srv_1`
    And I ran `weft servers rotate-key srv_1`
    When I run `weft activity`
    Then it prints "began an SSH session on srv_1 to add the key ssh-ed25519"
    And it prints "began an SSH session on srv_1 to check that Weft's new key signs in"
    And it prints "began an SSH session on srv_1 to take the key ssh-ed25519"
    And it prints "while rotating Weft's SSH key"

  Scenario: Taking Weft off a server writes its sessions down
    Given the server at 203.0.113.10 runs Ubuntu 24.04 and has Weft's key
    And I ran `weft servers install srv_1`
    And srv_1's agent has called in with 4096 MB
    And I ran `weft servers remove srv_1`
    When I run `weft activity`
    Then it prints "began an SSH session on srv_1 to take Weft off the server"
    And it prints "began an SSH session on srv_1 to take the key ssh-ed25519"
    And it prints "while removing the server"
