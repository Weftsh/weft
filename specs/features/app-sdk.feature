Feature: The app SDK
  An app built on `@weftsh/app` keeps its project's files in the team's own bucket and queues its own background jobs
  with the key Weft gives every app, reading nothing it was not already given, and knows a job's delivery is Weft's
  by that same key (decision 0105). Here the app is a Node server with the package's own files beside it, run by a
  real agent behind a real router.

  Background:
    Given the control plane is running
    And a bucket "acme-weft" that the key "AKIAACME" opens with the secret "s3cr3t-acme"
    And I ran `weft storage connect --endpoint https://s3.eu-central-1.amazonaws.com --region eu-central-1 --bucket acme-weft --access-key-id AKIAACME` with the secret "s3cr3t-acme"
    And I ran `weft projects create shop --repo acme/shop`
    And the repository acme/shop is an app built on Weft's SDK
    And a server is connected
    And I ran `weft deploy shop`
    And the server took its next job

  Scenario: The app keeps a file and reads it back, and the team sees it in its bucket
    When the app keeps "hello from the SDK" at "notes/hello.txt" with the SDK
    Then the app reads "hello from the SDK" from "notes/hello.txt" with the SDK
    And the bucket "acme-weft" holds "hello from the SDK" in shop's blobs at "notes/hello.txt"

  Scenario: The app lists its files under a prefix, and removes one
    Given the app kept "1,2,3" at "reports/may.csv" with the SDK
    And the app kept "4,5" at "reports/june.csv" with the SDK
    Then the app lists "reports/june.csv 3, reports/may.csv 5" under "reports/" with the SDK
    When the app removes "reports/may.csv" with the SDK
    Then the app lists "reports/june.csv 3" under "reports/" with the SDK
    And the app finds no file at "reports/may.csv" with the SDK

  Scenario: A job the app queues is delivered to it, and it knows the delivery is Weft's
    When the app queues a job for "/api/email" with {"to":"ada"} with the SDK
    And the server delivers its jobs
    Then the app was sent {"to":"ada"} at "/api/email" by Weft

  Scenario: A request that only claims to be a job's delivery is refused by the app
    Then a POST of {"to":"eve"} to the app at "/api/email" with another key is refused with status 401

  Scenario: The app is told why when Weft refuses it
    Given I ran `weft storage disconnect`
    When the app keeps "hello" at "notes/hello.txt" with the SDK, it is refused with "weft storage connect"
