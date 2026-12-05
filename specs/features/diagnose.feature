Feature: Diagnose a server
  When a server misbehaves, one command, or Diagnose on the Servers page, bundles what Weft knows of it for support:
  its agent's health, the apps on it and what is moving, where the team's builds are kept, and the recent activity
  that names it. Nothing secret is in it: no token, no key, no password, no variable's value and no bucket secret.

  Background:
    Given the control plane is running
    And a server is connected
    And the server takes its next job

  Scenario: The bundle says how the server's agent is and what it takes
    When I run `weft servers diagnose srv_1`
    Then the command succeeds
    And it prints "srv_1: online"
    And it prints "Its agent runs"
    And it prints "last called"
    And it prints "Takes prod, preview and build"
    And it prints "Builds are kept on each server's own disk"
    And it prints "weft --json servers diagnose srv_1"

  Scenario: The bundle names the apps placed on the server
    Given I ran `weft projects create shop --repo acme/shop`
    And the repository acme/shop builds with "mkdir -p out && echo built > out/index.html" into "out"
    And I ran `weft deploy shop`
    And the server took its next job
    When I run `weft servers diagnose srv_1`
    Then the command succeeds
    And it prints "Runs shop (512 MB)."
    When I run `weft --json servers diagnose srv_1`
    Then it prints "production"

  Scenario: The bundle holds the activity that names the server, and no other
    Given another server, srv_10, with 8192 MB calls in
    And I ran `weft servers label srv_10 preview`
    When two minutes pass
    And Weft looks at its servers
    And I run `weft servers diagnose srv_1`
    Then it prints "srv_1: offline"
    And it prints "srv_1 went offline"
    And it does not print "srv_10"

  Scenario: The bundle says where builds are kept, and never the bucket's secret
    Given a bucket "acme-weft" that the key "AKIAACME" opens with the secret "s3cr3t-acme"
    And I ran `weft storage connect --endpoint https://s3.eu-central-1.amazonaws.com --region eu-central-1 --bucket acme-weft --access-key-id AKIAACME` with the secret "s3cr3t-acme"
    When I run `weft --json servers diagnose srv_1`
    Then the command succeeds
    And it prints "acme-weft"
    And it does not print "s3cr3t-acme"
    And it does not print "AKIAACME"

  Scenario: A server Weft does not know is said to be unknown
    When I run `weft servers diagnose srv_nope`
    Then the command fails with exit code 5
