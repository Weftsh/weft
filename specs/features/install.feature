Feature: Installing Weft on a connected server
  Weft reaches the server over SSH with the key it made for it, asks what the server is, and installs the
  agent and router only on a server that can run them (decision 0016). The server's own key is kept the
  first time Weft connects; after that, Weft sends nothing to a server that presents another.

  Background:
    Given the control plane is running
    And I ran `weft servers connect 203.0.113.10 --user deploy`

  Scenario: A server running Ubuntu gets the agent and router
    Given the server at 203.0.113.10 runs Ubuntu 24.04 and has Weft's key
    When I run `weft servers install srv_1`
    Then the command succeeds
    And it prints "Installed Weft on srv_1 (Ubuntu 24.04.1 LTS, x86_64)"
    And the server at 203.0.113.10 ran the install script as root, once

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
    And it says "Ubuntu 22.04 or later"
    And the server at 203.0.113.10 never ran the install script

  Scenario: Weft says how to add its key when the server does not have it yet
    Given the server at 203.0.113.10 runs Ubuntu 24.04
    When I run `weft servers install srv_1`
    Then the command fails with exit code 6
    And it says "authorized_keys"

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
