Feature: Bring your own S3
  Saving bucket credentials runs a write, read and delete test, and a failure says exactly which
  permission is missing.

  Scenario: Credentials with every permission are accepted and leave nothing behind
    Given a bucket that allows writing, reading and deleting
    When I save its credentials
    Then they are accepted
    And the bucket is empty

  Scenario Outline: A missing permission is named
    Given a bucket that refuses to <operation>
    When I save its credentials
    Then they are refused with "the credentials cannot <operation> objects"

    Examples:
      | operation |
      | write     |
      | read      |
      | delete    |
