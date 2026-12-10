Feature: Cron jobs
  A vercel.json's crons run on the server that serves production, as Vercel's do: at each time the schedule
  names (in UTC) the server calls the cron's path with a GET, through its router, saying it is
  `vercel-cron/1.0`, and with `Authorization: Bearer <CRON_SECRET>` when the project sets CRON_SECRET.
  What each call answered is in the project's logs.

  Background:
    Given the control plane is running
    And I ran `weft projects create shop --repo acme/shop`
    And the repository acme/shop is an app with a cron calling "/api/digest" on "0 8 * * *"
    And a server is connected
    And it is 07:59 UTC on the server

  Scenario: A cron calls its path when its schedule comes round
    Given I ran `weft env set shop CRON_SECRET cron-secret-value --environment production`
    And I ran `weft deploy shop`
    And the server took its next job
    When it is 08:00 UTC on the server
    And the server runs its crons
    Then the app was called at "/api/digest" as "vercel-cron/1.0" with "Bearer cron-secret-value"
    And `weft logs shop` shows "GET /api/digest answered 200" from "cron"

  Scenario: A cron waits for its time, and runs once
    Given I ran `weft deploy shop`
    And the server took its next job
    When the server runs its crons
    Then the app was not called at "/api/digest"
    When it is 08:00 UTC on the server
    And the server runs its crons
    And the server runs its crons
    Then the app was called at "/api/digest" once

  Scenario: A cron runs once however many replicas serve production
    Given I ran `weft deploy shop`
    And the server took its next job
    And 20 slow requests to shop.weft.test were in flight and the server took its next turn
    When it is 08:00 UTC on the server
    And the server runs its crons
    And the server runs its crons
    Then the server runs three processes for shop
    And the app was called at "/api/digest" once

  Scenario: Previews never run crons
    Given I ran `weft deploy shop --branch feature/login`
    And the server took its next job
    When it is 08:00 UTC on the server
    And the server runs its crons
    Then the app was not called at "/api/digest"

  Scenario: A cron runs whatever the project's firewall lets in
    Given I ran `weft firewall allow shop 198.51.100.0/24`
    And I ran `weft deploy shop`
    And the server took its next job
    When it is 08:00 UTC on the server
    And the server runs its crons
    Then the app was called at "/api/digest" once
    And a visitor from 127.0.0.1 gets status 403 from "shop.weft.test/"

  Scenario: A cron runs on a production that asks people to sign in
    Given I ran `weft deploy shop`
    And the server took its next job
    And I ran `weft access protect-production shop on`
    And the server refreshes its routes
    When it is 08:00 UTC on the server
    And the server runs its crons
    Then the app was called at "/api/digest" once
    And a visitor from 203.0.113.7 gets status 401 from "shop.weft.test/"

  Scenario: A private production's crons run, though no visitor reaches it
    Given I ran `weft access private shop on`
    And I ran `weft deploy shop`
    And the server took its next job
    And the server refreshes its routes
    Then a visitor gets status 404 from "shop.weft.test/"
    When it is 08:00 UTC on the server
    And the server runs its crons
    Then the app was called at "/api/digest" once
    And `weft logs shop` shows "GET /api/digest answered 200" from "cron"
