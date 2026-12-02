Feature: A write sent again happens once
  An agent or a script that is not sure a write went through sends it again with the same idempotency key.
  The write happens once: the same request gets the first answer back, a different request under the same
  key is refused, and each caller's keys are their own. A key is kept for a day (decision 0031).

  Background:
    Given the control plane is running
    And I ran `weft projects create shop --repo acme/shop`

  Scenario: A deploy sent twice with the same key deploys once
    When I run `weft deploy shop --branch fix/login --idempotency-key deploy-42`
    And I run `weft deploy shop --branch fix/login --idempotency-key deploy-42`
    Then the command succeeds
    And it prints what the command before it printed
    And shop has 1 deployment

  Scenario: Another request under a used key is refused
    Given I ran `weft deploy shop --branch fix/login --idempotency-key deploy-42`
    When I run `weft deploy shop --branch other --idempotency-key deploy-42`
    Then the command fails with exit code 3
    And it says "was used for another request"
    And shop has 1 deployment

  Scenario: A token shown once is shown again only to a retry of the same request
    When I run `weft tokens create --name claude --project shop --idempotency-key token-1`
    And I run `weft tokens create --name claude --project shop --idempotency-key token-1`
    Then it prints what the command before it printed
    And `weft tokens list` lists 1 token

  Scenario: Each caller's keys are their own, and a key is new again a day later
    Given I made an agent token "claude" with `weft tokens create --name claude --project shop`
    And I ran `weft deploy shop --branch fix/login --idempotency-key deploy-42`
    When the agent runs `weft deploy shop --branch fix/login --idempotency-key deploy-42`
    Then shop has 2 deployments
    When 2 days pass
    And I run `weft deploy shop --branch fix/login --idempotency-key deploy-42`
    Then shop has 3 deployments
