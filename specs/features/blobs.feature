Feature: Blobs
  A project keeps files in its team's own bucket, under `blobs/<project id>/`, and their bytes move straight between
  whoever holds a signed URL and the bucket: the control plane signs the URL and never carries the file (decision
  0058). The team's people, agents that reach production and the app's own production key use them; a preview's
  key cannot, as a preview runs any branch's code.

  Background:
    Given the control plane is running
    And a bucket "acme-weft" that the key "AKIAACME" opens with the secret "s3cr3t-acme"
    And I ran `weft storage connect --endpoint https://s3.eu-central-1.amazonaws.com --region eu-central-1 --bucket acme-weft --access-key-id AKIAACME` with the secret "s3cr3t-acme"
    And I ran `weft projects create shop --repo acme/shop`
    And a file "avatar.png" holding "a picture of ada"

  Scenario: A file put with the CLI comes back the same, from the team's own bucket
    When I run `weft blobs put shop --file avatar.png --path avatars/ada.png`
    Then the command succeeds
    And it prints "Put avatars/ada.png (16 bytes)"
    And the bucket "acme-weft" holds "a picture of ada" in shop's blobs at "avatars/ada.png"
    When I run `weft blobs get shop --path avatars/ada.png --out copy.png`
    Then the command succeeds
    And the file "copy.png" holds "a picture of ada"

  Scenario: A file larger than a bucket takes in one piece is refused before any of it is sent
    Given a file "backup.tar" of 5368709121 bytes
    When I run `weft blobs put shop --file backup.tar --path backup.tar`
    Then the command fails with exit code 3
    And it says "backup.tar is 5.1 GiB, larger than the 5 GiB that `weft blobs` moves in one piece"
    When I run `weft blobs put --help`
    Then it prints "5 GiB at most"

  Scenario: Blobs are listed by path with their sizes, under a prefix
    Given I ran `weft blobs put shop --file avatar.png --path avatars/ada.png`
    And I ran `weft blobs put shop --file avatar.png --path exports/2026.csv`
    When I run `weft blobs list shop --prefix avatars/`
    Then the command succeeds
    And it prints "avatars/ada.png"
    And it prints "16 bytes"
    And it does not print "exports/2026.csv"

  Scenario: A signed URL opens its one file, for its one method, until it expires
    Given I ran `weft blobs put shop --file avatar.png --path avatars/ada.png`
    When I run `weft blobs url shop --path avatars/ada.png --expires 60`
    Then the command succeeds
    And the URL it printed answers 200 with "a picture of ada"
    And the URL it printed refuses a file sent to it
    And the URL it printed, changed to "avatars/bob.png", is refused
    When 61 seconds pass
    Then the URL it printed is refused

  Scenario: A removed blob is gone
    Given I ran `weft blobs put shop --file avatar.png --path avatars/ada.png`
    When I run `weft blobs rm shop --path avatars/ada.png`
    Then the command succeeds
    And it prints "Removed avatars/ada.png"
    When I run `weft blobs get shop --path avatars/ada.png --out copy.png`
    Then the command fails with exit code 5
    And it says "there is no blob at avatars/ada.png"

  Scenario: A path that could climb out of its project is refused
    When I run `weft blobs url shop --path ../blog/secrets.txt`
    Then the command fails with exit code 3
    And it says "is not a part of a blob's path"

  Scenario: Without a bucket, blobs are refused with how to connect one
    Given I ran `weft storage disconnect`
    When I run `weft blobs list shop`
    Then the command fails with exit code 6
    And it says "weft storage connect"

  Scenario: A token that reaches only previews cannot touch production's files
    Given I made an agent token "ci" with `weft tokens create --name ci --project shop`
    When the agent runs `weft blobs list shop`
    Then the command fails with exit code 4
    And it says "reaches the previews of shop only"

  Scenario: The app keeps a file with its own key, from production only
    Given I ran `weft projects create blog --repo acme/blog`
    And the repository acme/shop is an app that queues jobs
    And a server is connected
    And I ran `weft deploy shop`
    And the server took its next job
    And I ran `weft deploy shop --branch feature/login`
    And the server took its next job
    When the app keeps "hello from shop" at "notes/hello.txt"
    And I run `weft blobs get shop --path notes/hello.txt --out hello.txt`
    Then the file "hello.txt" holds "hello from shop"
    And the app's preview key is refused with status 403 when it keeps a blob for shop
    And the app's production key is refused with status 403 when it keeps a blob for blog
