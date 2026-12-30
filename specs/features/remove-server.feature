Feature: Removing a server
  A server Weft did not make leaves its team when it is removed (decision 0063). Weft refuses while an app runs on
  it, as it refuses to destroy a server it made, and says to drain it first, which moves its apps (decision 0071). It
  refuses while a marketplace service is on it too, and says how to take its data to another server (decision 2051). Otherwise it takes itself off the server over SSH (the agent, the
  router, every app and all they kept) and takes its own key's line out of `authorized_keys`, forgets that key, and
  answers its agent no more, so the key the install left there opens nothing. A server Weft cannot reach is removed all the same, and Weft says what
  to run on it.

  Background:
    Given the control plane is running
    And I ran `weft servers connect 203.0.113.10 --user deploy`
    And the server at 203.0.113.10 runs Ubuntu 24.04 and has Weft's key
    And I ran `weft servers install srv_1`
    And srv_1's agent has called in with 4096 MB

  Scenario: Weft takes itself off a server that runs nothing, and its key opens nothing after
    When I run `weft servers remove srv_1`
    Then the command succeeds
    And it prints "Removed srv_1 and took Weft off it."
    And the server at 203.0.113.10 ran weft-uninstall as root, once
    And the server at 203.0.113.10 lets in no key of Weft's
    And `weft servers list` shows srv_1 as "removed"
    And an agent holding that key is refused when it asks for work as srv_1
    And Weft keeps no key for srv_1

  Scenario: A server an app runs on is kept as it was, and nothing is run on it
    Given I ran `weft projects create shop --repo acme/shop`
    And I ran `weft deploy shop`
    When srv_1 asks for work
    And I run `weft servers remove srv_1`
    Then the command fails with exit code 6
    And it says "srv_1 still runs 1 app(s): drain it first with `weft servers drain srv_1`"
    And the server at 203.0.113.10 never ran weft-uninstall
    And `weft servers list` shows srv_1 as "online"
    And an agent holding that key may ask for work as srv_1

  Scenario: A server a marketplace service is on is kept as it was, and Weft says how to take its data elsewhere
    Given the marketplace service shop-db is on srv_1
    When I run `weft servers remove srv_1`
    Then the command fails with exit code 6
    And it says "srv_1 runs shop-db, and a service does not move to another server: back it up (`weft marketplace backup shop-db`), delete it once the backup is complete (`weft marketplace delete shop-db`), then provision it on another server, restore the backup there and link it to its apps again"
    And the server at 203.0.113.10 never ran weft-uninstall
    And `weft servers list` shows srv_1 as "online"
    And an agent holding that key may ask for work as srv_1

  Scenario: A server Weft cannot reach is removed all the same, and Weft says what to run on it
    When the server at 203.0.113.10 presents another host key
    And I run `weft servers remove srv_1`
    Then the command succeeds
    And it prints "host key"
    And it prints "run `sudo weft-uninstall` on it"
    And the server at 203.0.113.10 never ran weft-uninstall
    And an agent holding that key is refused when it asks for work as srv_1

  Scenario: A server removed already is said to be
    Given I ran `weft servers remove srv_1`
    When I run `weft servers remove srv_1`
    Then the command fails with exit code 6
    And it says "srv_1 was removed already"
    And the server at 203.0.113.10 ran weft-uninstall as root, once

  Scenario: A server that is not the team's is not found
    When I run `weft servers remove srv_404`
    Then the command fails with exit code 5
    And it says "no server srv_404"

  Scenario: A server connected but never installed is removed, and listed as never seen
    Given I ran `weft servers connect 203.0.113.11`
    When I run `weft servers remove srv_2`
    Then the command succeeds
    And it prints "Removed srv_2."
    And the server at 203.0.113.11 never ran weft-uninstall
    And `weft servers list` shows srv_2 as "removed"
    And `weft servers list` shows srv_2 as "never"
    And `weft servers list` shows srv_2 as "-"
