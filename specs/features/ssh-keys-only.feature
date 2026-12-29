Feature: Root turns SSH passwords off
  On a server its owner connected, Weft leaves SSH as they keep it (decision 0108). Root there turns passwords off with
  one command, `weft-ssh-keys-only on`, which first looks for proof that somebody can still get in: a sign-in of the last
  seven days, by a key that is still there and is not Weft's (decision 2034).

  Scenario: Weft's key alone has signed in, and passwords stay on
    Given a connected server where only Weft's key has signed in this week
    When root there runs `weft-ssh-keys-only on`
    Then it is refused, and says to sign in once with a key of one's own
    And that server still takes SSH passwords

  Scenario: The owner's key has signed in and is commented out since, and passwords stay on
    Given a connected server where the owner's key signed in this week and is commented out since
    When root there runs `weft-ssh-keys-only on`
    Then it is refused, and says to sign in once with a key of one's own
    And that server still takes SSH passwords

  Scenario: The owner's key signed in before the server's accounts were changed, and passwords stay on
    Given a connected server whose accounts were changed after the owner's key signed in this week
    When root there runs `weft-ssh-keys-only on`
    Then it is refused, and says to sign in once with a key of one's own
    And that server still takes SSH passwords

  Scenario: The owner's key has signed in, and passwords go off
    Given a connected server where the owner's key has signed in this week
    When root there runs `weft-ssh-keys-only on`
    Then it says that SSH passwords are off, and to try a second connection before closing this one
    And that server takes no SSH passwords

  Scenario: Root turns passwords on again
    Given a connected server where the owner's key has signed in this week
    And root there ran `weft-ssh-keys-only on`
    When root there runs `weft-ssh-keys-only off`
    Then that server still takes SSH passwords
