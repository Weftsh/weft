Feature: Bring your own S3
  A team connects its own S3-compatible bucket, so builds and snapshots live with the team and an app can move
  between servers. Saving the credentials runs a write, read and delete test first; a failure says exactly which
  permission is missing and keeps nothing; the secret is never shown again.

  Background:
    Given the control plane is running

  Scenario: Credentials with every permission are accepted and leave nothing behind
    Given a bucket "acme-weft" that the key "AKIAACME" opens with the secret "s3cr3t-acme"
    When I run `weft storage connect --endpoint https://s3.eu-central-1.amazonaws.com --region eu-central-1 --bucket acme-weft --access-key-id AKIAACME` with the secret "s3cr3t-acme"
    Then the command succeeds
    And it prints "Connected acme-weft/weft/: writing, reading and deleting all worked"
    And the bucket "acme-weft" is empty
    When I run `weft storage show`
    Then it prints "The team's bucket is acme-weft/weft/"
    And it prints "AKIAACME"
    And it does not print "s3cr3t-acme"

  Scenario Outline: A missing permission is named, and nothing is kept
    Given a bucket "acme-weft" that the key "AKIAACME" opens with the secret "s3cr3t-acme"
    And the bucket's policy refuses to <operation>
    When I run `weft storage connect --endpoint https://s3.eu-central-1.amazonaws.com --region eu-central-1 --bucket acme-weft --access-key-id AKIAACME` with the secret "s3cr3t-acme"
    Then the command fails with exit code 3
    And it says "the credentials cannot <operation> objects"
    When I run `weft storage show`
    Then it prints "No bucket is connected"

    Examples:
      | operation |
      | write     |
      | read      |
      | delete    |

  Scenario: A wrong secret is refused, and nothing is kept
    Given a bucket "acme-weft" that the key "AKIAACME" opens with the secret "s3cr3t-acme"
    When I run `weft storage connect --endpoint https://s3.eu-central-1.amazonaws.com --region eu-central-1 --bucket acme-weft --access-key-id AKIAACME` with the secret "a-guess"
    Then the command fails with exit code 3
    When I run `weft storage show`
    Then it prints "No bucket is connected"

  Scenario: An endpoint that is not an address is refused before anything is sent
    When I run `weft storage connect --endpoint s3.amazonaws.com/acme --region eu-central-1 --bucket acme-weft --access-key-id AKIAACME` with the secret "s3cr3t-acme"
    Then the command fails with exit code 3
    And it says "is not an S3 endpoint"

  Scenario: Disconnecting forgets the bucket, and what is in it stays there
    Given a bucket "acme-weft" that the key "AKIAACME" opens with the secret "s3cr3t-acme"
    And I ran `weft storage connect --endpoint https://s3.eu-central-1.amazonaws.com --region eu-central-1 --bucket acme-weft --access-key-id AKIAACME` with the secret "s3cr3t-acme"
    When I run `weft storage disconnect`
    Then it prints "Disconnected the bucket. What is in it stays there."
    When I run `weft storage show`
    Then it prints "No bucket is connected"
