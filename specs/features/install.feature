Feature: Installing Weft on a connected server
  Weft reaches the server over SSH with the key it made for it, asks what the server is, and installs the
  agent and router only on a server that can run them: Ubuntu 24.04 or Debian 13, or later, with systemd 254 or
  later (decisions 0016 and 0091). The server's own key is kept the first time Weft connects; after that, Weft
  sends nothing to a server that presents another. The install leaves an install key on the server, which Weft
  answers with the server's agent key and takes no more once the agent has used that (decision 0180).

  Background:
    Given the control plane is running
    And I ran `weft servers connect 203.0.113.10 --user deploy`

  Scenario: A server running Ubuntu gets the agent and router
    Given the server at 203.0.113.10 runs Ubuntu 24.04 and has Weft's key
    When I run `weft servers install srv_1`
    Then the command succeeds
    And it prints "Installed Weft on srv_1 (Ubuntu 24.04.1 LTS, x86_64)"
    And the server at 203.0.113.10 ran the install script as root, once
    And the install left the server's SSH and firewall as its owner keeps them

  Scenario: A user who is not root installs through sudo
    Given the server at 203.0.113.10 runs Ubuntu 24.04 and has Weft's key, and deploy may use sudo
    When I run `weft servers install srv_1`
    Then the command succeeds
    And the server at 203.0.113.10 ran the install script with sudo

  Scenario: A server that cannot run Weft is told what to change, and nothing is installed
    Given the server at 203.0.113.10 runs CentOS 7 and has Weft's key
    When I run `weft servers install srv_1`
    Then the command fails with exit code 6
    And it says "CentOS Linux 7"
    And it says "Ubuntu 24.04 or later"
    And the server at 203.0.113.10 never ran the install script

  Scenario: An older Ubuntu is told how to upgrade, and nothing is installed
    Given the server at 203.0.113.10 runs Ubuntu 22.04 and has Weft's key
    When I run `weft servers install srv_1`
    Then the command fails with exit code 6
    And it says "Ubuntu 22.04.5 LTS"
    And it says "hold each app to its own limits"
    And it says "do-release-upgrade"
    And the server at 203.0.113.10 never ran the install script

  Scenario: An older Debian is told how to upgrade, and nothing is installed
    Given the server at 203.0.113.10 runs Debian 12 and has Weft's key
    When I run `weft servers install srv_1`
    Then the command fails with exit code 6
    And it says "Debian GNU/Linux 12 (bookworm)"
    And it says "Debian 13 (trixie)"
    And the server at 203.0.113.10 never ran the install script

  Scenario: A server whose systemd is older than 254 is told why, and nothing is installed
    Given the server at 203.0.113.10 runs Ubuntu 24.04 with systemd 252 and has Weft's key
    When I run `weft servers install srv_1`
    Then the command fails with exit code 6
    And it says "systemd is 252"
    And it says "254 or later"
    And the server at 203.0.113.10 never ran the install script

  Scenario: Weft says how to add its key when the server does not have it yet
    Given the server at 203.0.113.10 runs Ubuntu 24.04
    When I run `weft servers install srv_1`
    Then the command fails with exit code 6
    And it says "authorized_keys"

  Scenario: An install that runs out of time says how far it got
    Given the server at 203.0.113.10 runs Ubuntu 24.04 and has Weft's key, and its install outlasts Weft's wait
    When I run `weft servers install srv_1`
    Then the command fails with exit code 7
    And it says "still running after 600 seconds"
    And it says "the archive's indexes did not all download"

  Scenario: A server that presents another key later is sent nothing
    Given the server at 203.0.113.10 runs Ubuntu 24.04 and has Weft's key
    And I ran `weft servers install srv_1`
    When the server at 203.0.113.10 presents another host key
    And I run `weft servers install srv_1`
    Then the command fails with exit code 6
    And it says "host key"
    And the server at 203.0.113.10 ran the install script as root, once

  Scenario: Each server's agent gets a key of its own, which acts for that server alone
    Given the server at 203.0.113.10 runs Ubuntu 24.04 and has Weft's key
    When I run `weft servers install srv_1`
    Then the install script gave the agent a key of its own, not the operator's agent token
    And an agent holding that key may ask for work as srv_1
    But an agent holding that key is refused when it asks for work as srv_2
    And an agent holding that key with one character changed is refused

  Scenario: The key an install leaves on a server stops working once the agent has the server's own key
    Given the server at 203.0.113.10 runs Ubuntu 24.04 and has Weft's key
    When I run `weft servers install srv_1`
    Then an agent holding that key is handed the server's own key each time it asks for work as srv_1, until it uses it
    When the agent asks for work as srv_1 with the key it was handed
    Then an agent holding that key is refused, and told to install the server again

  Scenario: Installing a server again gives it a key that works
    Given the server at 203.0.113.10 runs Ubuntu 24.04 and has Weft's key
    And I ran `weft servers install srv_1`
    And the agent asked for work as srv_1 with the key it was handed
    When I run `weft servers install srv_1`
    Then an agent holding that key may ask for work as srv_1
