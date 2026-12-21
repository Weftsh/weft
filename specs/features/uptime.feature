Feature: Uptime checks
  Weft checks each project's production once a minute from outside, the way a visitor reaches it, and says when
  it stops answering and when it answers again: once each, in the team's activity log, beside the deploy that
  caused it. `weft uptime` (and the MCP tool, which reads the same) says whether production is up and since
  when, how much of the last day it answered, its outages and its newest checks (decision 0055).

  Background:
    Given the control plane is running
    And I ran `weft projects create shop --repo acme/shop`
    And the repository acme/shop is an app that answers "hello"
    And a server is connected
    And I ran `weft deploy shop`
    And the server took its next job

  Scenario: Production that answers is up
    When Weft checks production
    Then `weft uptime shop` shows "shop's production is up"
    And `weft uptime shop` shows "answered 1 of 1 checks in the last 24 hours"

  Scenario: Production that stops answering is down after two checks in a row, and the team is told once
    Given Weft checked production
    When the app's process on that server dies
    And a minute later Weft checks production
    Then `weft uptime shop` shows "shop's production is up"
    When a minute later Weft checks production
    Then `weft uptime shop` shows "shop's production is down"
    And `weft activity` says once "shop's production is down [prj_1]: 502"
    When a minute later Weft checks production
    Then `weft activity` says once "shop's production is down [prj_1]: 502"
    When the server takes its next turn
    And a minute later Weft checks production
    Then `weft uptime shop` shows "shop's production is up"
    And `weft activity` says once "shop's production is back up [prj_1] after 3 minutes"

  Scenario: Production is checked once a minute, however often the check runs
    When Weft checks production
    And Weft checks production
    Then `weft uptime shop` shows "answered 1 of 1 checks in the last 24 hours"

  Scenario: A frozen production is checked without being woken
    Given I ran `weft projects update shop --freeze-production 30`
    And the server refreshes its routes
    And nobody opens anything on the server for 31 minutes
    When Weft checks production
    Then the server runs no process for shop
    And `weft uptime shop` shows "shop's production is up"

  Scenario: A project with no production is not checked
    When I run `weft projects create blog --repo acme/blog`
    And Weft checks production
    Then `weft uptime blog` shows "blog has no production yet, so nothing checks it"

  Scenario: A project taken down is not checked, so its team is not told its production is down
    Given Weft checked production
    And I ran `weft abuse takedown shop --reason "Phishing for a bank's customers"`
    When a minute later Weft checks production
    And a minute later Weft checks production
    Then `weft uptime shop` shows "answered 1 of 1 checks in the last 24 hours"

  Scenario: A private project is not checked from outside, so its team is not told its production is down
    Given Weft checked production
    And I ran `weft access private shop on`
    When a minute later Weft checks production
    And a minute later Weft checks production
    Then `weft uptime shop` shows "shop is private: it has no public address, so nothing checks it from outside."
    When I run `weft access private shop off`
    Then `weft uptime shop` shows "answered 1 of 1 checks in the last 24 hours"
