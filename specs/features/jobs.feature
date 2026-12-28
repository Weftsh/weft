Feature: Background jobs
  An app queues a job with its own key, `WEFT_TOKEN`, which Weft gives every build and app; a person or an agent
  queues one with `weft jobs enqueue`. A job is a POST of its payload to a path of the project's production,
  made by the server that runs production, through its router, as `weft-jobs/1.0` with
  `Authorization: Bearer <WEFT_TOKEN>`, and made again after a backoff until the app answers 2xx or the job's
  attempts run out (decision 0057).

  Background:
    Given the control plane is running
    And I ran `weft projects create shop --repo acme/shop`
    And the repository acme/shop is an app that queues jobs
    And a server is connected
    And I ran `weft deploy shop`
    And the server took its next job

  Scenario: The app queues a job with its own key, and production is sent it
    When the app queues a job for "/api/email" with {"to":"ada"}
    And the server delivers its jobs
    Then the app was sent {"to":"ada"} at "/api/email" as "weft-jobs/1.0" with its own key
    And `weft jobs list shop` shows "done"

  Scenario: A job the app fails is tried again after a backoff, and is dead once its attempts run out
    Given I ran `weft jobs enqueue shop --path /api/fail --attempts 2`
    When the server delivers its jobs
    Then the app was sent a job at "/api/fail" 1 time
    And `weft jobs list shop` shows "answered 500"
    When the server delivers its jobs
    Then the app was sent a job at "/api/fail" 1 time
    When 10 seconds pass
    And the server delivers its jobs
    Then the app was sent a job at "/api/fail" 2 times
    And `weft jobs list shop` shows "dead"

  Scenario: A job waits for its delay
    Given I ran `weft jobs enqueue shop --path /api/later --delay 60`
    When the server delivers its jobs
    Then the app was sent a job at "/api/later" 0 times
    When 60 seconds pass
    And the server delivers its jobs
    Then the app was sent a job at "/api/later" 1 time

  Scenario: A job of an app that is not live yet waits with all its attempts, and is delivered once the app is live
    Given I ran `weft projects create blog --repo acme/shop`
    And I ran `weft projects update blog --build-command "exit 1"`
    And I ran `weft deploy blog`
    And the server took its next job
    And I ran `weft jobs enqueue blog --path /api/email --attempts 1`
    And I ran `weft jobs enqueue shop --path /api/email`
    When the server delivers its jobs
    Then `weft jobs list shop` shows "done"
    And `weft jobs list blog` shows "waiting"
    And `weft jobs list blog` shows "0 of 1"
    Given I ran `weft projects update blog --build-command ""`
    And I ran `weft deploy blog`
    When the server takes its next job
    Then the server built it and reported back
    When the server delivers its jobs
    Then `weft jobs list blog` shows "done"

  Scenario: Jobs reach production whatever its firewall lets in
    Given I ran `weft firewall allow shop 198.51.100.0/24`
    And the server refreshes its routes
    And I ran `weft jobs enqueue shop --path /api/email`
    Then a visitor from 203.0.113.7 gets status 403 from "shop.weft.test/"
    When the server delivers its jobs
    Then the app was sent a job at "/api/email" 1 time

  Scenario: Jobs reach a private production, though no visitor reaches it
    Given I ran `weft access private shop on`
    And the server refreshes its routes
    And I ran `weft jobs enqueue shop --path /api/email`
    Then a visitor gets status 404 from "shop.weft.test/"
    When the server delivers its jobs
    Then the app was sent a job at "/api/email" 1 time
    And `weft jobs list shop` shows "done"

  Scenario: Jobs reach a production that asks people to sign in
    Given I ran `weft access protect-production shop on`
    And the server refreshes its routes
    And I ran `weft jobs enqueue shop --path /api/email`
    Then a visitor from 203.0.113.7 gets status 401 from "shop.weft.test/"
    When the server delivers its jobs
    Then the app was sent a job at "/api/email" 1 time
    And `weft jobs list shop` shows "done"

  Scenario: An app's key queues its own project's jobs from production, and does nothing else
    Given I ran `weft projects create blog --repo acme/blog`
    And I ran `weft deploy shop --branch feature/login`
    And the server took its next job
    Then the app's production key is refused with status 403 when it deploys shop
    And the app's production key is refused with status 403 when it reads shop's production variables
    And the app's production key is refused with status 403 when it queues a job for blog
    And the app's preview key is refused with status 403 when it queues a job for shop
    And the app's production key with blog written in for shop is refused with status 401

  Scenario: A person sees each job's size, never its payload
    Given I ran `weft jobs enqueue shop --path /api/email --payload secret=hunter2`
    Then `weft jobs list shop` shows "14 bytes"
    And `weft jobs list shop --json` does not show "hunter2"
