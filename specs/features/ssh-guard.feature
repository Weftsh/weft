Feature: Root turns the block on SSH guessing on or off
  Weft can shut an address that guesses SSH passwords out of a server's SSH for ten minutes. On a server its owner
  connected that is off until root there turns it on, with one command, `weft-ssh-guard on` (decision 2042).

  Scenario: Root turns it on, looks at it, and turns it off again
    Given a connected server whose runtime service is running
    Then `weft-ssh-guard status` there says "off: the default on a server somebody connected"
    When root there runs `weft-ssh-guard on`
    Then it answers "The block on SSH guessing is on: 5 failed sign-ins from one address within 10 minutes"
    And that server's firewall can shut an address out of SSH
    And `weft-ssh-guard status` there says "on: root chose that"
    And `weft-ssh-guard status` there says "0 addresses are blocked"
    When root there runs `weft-ssh-guard off`
    Then it answers "The block on SSH guessing is off, and every block is gone"
    And that server's firewall shuts nobody out of SSH
    And `weft-ssh-guard status` there says "off: root chose that"

  Scenario: The server's sshd writes host names, and the log says whose wrong passwords are not counted
    Given a connected server whose runtime service is running
    And its sshd is set to "UseDNS yes", "UsePAM yes" and "KbdInteractiveAuthentication yes"
    When root there runs `weft-ssh-guard on`
    Then it answers "The block on SSH guessing is on"
    And its runtime service's log says "wrong passwords through keyboard-interactive are not counted on this server"
    And its runtime service's log says "`UseDNS no` in sshd's settings makes them count"

  Scenario: The runtime service does not run, and the command does not say that it is on
    Given a connected server whose runtime service is stopped
    When root there runs `weft-ssh-guard on`
    Then it fails, and says "it is not yet at work"
    And it fails, and says "journalctl -u weft-runtime"

  Scenario: Somebody who is not root is refused
    Given a connected server whose runtime service is running
    When somebody who is not root there runs `weft-ssh-guard on`
    Then it fails, and says "run this as root, or with sudo"
    And `weft-ssh-guard status` there says "off: the default on a server somebody connected"
