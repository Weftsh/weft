Feature: Outbound webhooks
  A team names an HTTPS address and Weft queues a Standard Webhook there. The signing secret is shown once,
  when the webhook is created, and a private or local address is refused.

  Scenario: A webhook is created and a test delivery is queued
    Given the control plane is running
    When I run `weft webhooks create --url https://hooks.example.com/weft --event deploy.succeeded`
    Then the command succeeds
    And it prints "Signing secret (shown once): whsec_"
    And it prints "whook_"
    When I test the webhook just created
    Then the command succeeds
    And it prints "deploy.succeeded"
    When I list deliveries for the webhook just created
    Then the command succeeds
    And it prints "deploy.succeeded"
    And it prints "pending"

  Scenario: A private address is refused
    Given the control plane is running
    When I run `weft webhooks create --url https://127.0.0.1/hook --event deploy.succeeded`
    Then it fails with "not a webhook URL"

  Scenario: An address that can never receive anything is refused, and the refusal says why
    Given the control plane is running
    When I run `weft webhooks create --url https://localhost/hook --event deploy.succeeded`
    Then the command fails with exit code 3
    And it fails with "not a private or local address"
    When I run `weft webhooks create --url https://hooks.example.com:0/hook --event deploy.succeeded`
    Then the command fails with exit code 3
    And it fails with "its port is a number from 1 to 65535, or left out for 443"
    When I run `weft webhooks create --url https://shop:pa/ss@hooks.example.com/hook --event deploy.succeeded`
    Then the command fails with exit code 3
    And it fails with "use https://host/path with no username or password"
    When I run `weft webhooks`
    Then the command succeeds
    And it does not print "/hook"

  Scenario: Listing webhooks does not show the signing secret
    Given the control plane is running
    When I run `weft webhooks create --url https://hooks.example.com/weft --event server.offline`
    Then the command succeeds
    When I run `weft webhooks`
    Then the command succeeds
    And it prints "https://hooks.example.com/weft"
    And it prints "server.offline"
    And it does not print "whsec_"
