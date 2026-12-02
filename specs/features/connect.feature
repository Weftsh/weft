Feature: Connecting a server
  A server is connected over SSH once (decision 0016): Weft makes it a key of its own, the person adds the
  public half to the server, and Weft installs the agent and router with it. The private half never leaves
  the control plane, and is kept sealed.

  Background:
    Given the control plane is running

  Scenario: Connecting a server gives the key to add to it
    When I run `weft servers connect 203.0.113.10 --user deploy`
    Then the command succeeds
    And it prints "ssh-ed25519 "
    And it prints "deploy@203.0.113.10"
    And it prints ">> ~/.ssh/authorized_keys"
    And it prints "weft servers install"

  Scenario: Each server gets a key of its own
    Given I ran `weft servers connect 203.0.113.10`
    When I run `weft servers connect 203.0.113.11`
    Then the two public keys differ

  Scenario: A server waiting for its key is listed as not installed
    Given I ran `weft servers connect 203.0.113.10`
    When I run `weft servers list`
    Then it prints "203.0.113.10"
    And it prints "not installed"

  Scenario: An address that is not a host is refused
    When I run `weft servers connect "evil.example; rm -rf /"`
    Then the command fails with exit code 3
