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
    Then it prints "Servers keep their builds in acme-weft/weft/"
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

  Scenario: The policy for the key reaches only Weft's prefix, and a prefix that climbs out is refused
    When I run `weft storage policy --bucket acme-weft`
    Then the command succeeds
    And it prints "arn:aws:s3:::acme-weft/weft/*"
    And it prints "s3:DeleteObject"
    And it prints "Backblaze B2: an application key for acme-weft, with the file name prefix weft/"
    When I run `weft storage policy --bucket acme-weft --prefix ../up`
    Then the command fails with exit code 3
    And it says "is not a prefix"

  Scenario: Disconnecting forgets the bucket, and what is in it stays there
    Given a bucket "acme-weft" that the key "AKIAACME" opens with the secret "s3cr3t-acme"
    And I ran `weft storage connect --endpoint https://s3.eu-central-1.amazonaws.com --region eu-central-1 --bucket acme-weft --access-key-id AKIAACME` with the secret "s3cr3t-acme"
    When I run `weft storage disconnect`
    Then it prints "Disconnected the bucket: servers keep new builds on their own disk. What is in it stays there."
    When I run `weft storage show`
    Then it prints "No bucket is connected"

  Scenario: A server that lost its builds takes them from the bucket, and builds nothing
    Given a bucket "acme-weft" that the key "AKIAACME" opens with the secret "s3cr3t-acme"
    And I ran `weft storage connect --endpoint https://s3.eu-central-1.amazonaws.com --region eu-central-1 --bucket acme-weft --access-key-id AKIAACME` with the secret "s3cr3t-acme"
    And I ran `weft projects create shop --repo acme/shop`
    And the repository acme/shop is an app that answers "v1"
    And a server is connected
    And I ran `weft deploy shop`
    And the server took its next job
    Then the bucket "acme-weft" comes to hold shop's build
    When the repository acme/shop cannot be reached
    And the server starts again with a new data folder
    And the server takes its next job
    Then the router on that server answers "shop.weft.test/" with "v1 at /"
    And shop still has one deployment, and production serves it
    When I run `weft logs shop`
    Then it prints "took the build from the team's bucket"

  Scenario: A bucket the server cannot read is passed over, and the app is built again
    Given a bucket "acme-weft" that the key "AKIAACME" opens with the secret "s3cr3t-acme"
    And I ran `weft storage connect --endpoint https://s3.eu-central-1.amazonaws.com --region eu-central-1 --bucket acme-weft --access-key-id AKIAACME` with the secret "s3cr3t-acme"
    And I ran `weft projects create shop --repo acme/shop`
    And the repository acme/shop is an app that answers "v1"
    And a server is connected
    And I ran `weft deploy shop`
    And the server took its next job
    And the bucket "acme-weft" comes to hold shop's build
    When the bucket's policy refuses to read
    And the server starts again with a new data folder
    And the server takes its next job
    Then the router on that server answers "shop.weft.test/" with "v1 at /"
    When I run `weft logs shop`
    Then it prints "could not take the build from the team's bucket"

  Scenario: A bucket that stops answering a server reads as degraded, until it answers again
    Given a bucket "acme-weft" that the key "AKIAACME" opens with the secret "s3cr3t-acme"
    And I ran `weft storage connect --endpoint https://s3.eu-central-1.amazonaws.com --region eu-central-1 --bucket acme-weft --access-key-id AKIAACME` with the secret "s3cr3t-acme"
    And I ran `weft projects create shop --repo acme/shop`
    And the repository acme/shop is an app that answers "v1"
    And a server is connected
    When the bucket's policy refuses to write
    And I run `weft deploy shop`
    And the server takes its next job
    Then the router on that server answers "shop.weft.test/" with "v1 at /"
    And the server comes to say the team's bucket does not answer it
    When I run `weft storage show`
    Then it prints "Degraded: the bucket stopped answering one of the team's servers."
    And it prints "srv_1"
    And it prints "the store refused to write: the credentials lack that permission"
    When I run `weft servers diagnose srv_1`
    Then it prints "The bucket stopped answering it"
    When the bucket's policy allows everything again
    And a minute later the server takes its next turn
    Then the server comes to say the team's bucket answers it
    And the bucket "acme-weft" comes to hold shop's build
    When I run `weft storage show`
    Then it does not print "Degraded"
