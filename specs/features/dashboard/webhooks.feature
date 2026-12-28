@browser
Feature: The dashboard: outbound webhooks
  A member names an HTTPS endpoint on the Team page's Webhooks tab, and the events it receives. The signing
  secret is shown once, when the endpoint is added, and the list afterwards holds the address and its events
  with no secret (decision 0209).

  Background:
    Given octocat is a member of the team

  Scenario: Adding an endpoint shows its signing secret once, then lists the address without it
    When I open the team's webhooks signed in as "octocat"
    And I add the webhook "https://hooks.example.com/weft" for "deploy.succeeded"
    Then I see a signing secret shown once
    And the webhooks list has "https://hooks.example.com/weft" for "deploy.succeeded" with no secret
    And the API lists "https://hooks.example.com/weft" for "deploy.succeeded" with no secret

  Scenario: A long webhook URL wraps in the one-time secret and Confirm without sideways scroll
    When I open the team's webhooks signed in as "octocat"
    And I add the webhook "https://hooks.example.com/wh_0123456789abcdefghijklmnopqrstuvwxyzABCDEFGHIJKLMNOPQRSTUVWXYZ" for "deploy.succeeded"
    Then I see a signing secret shown once
    And the one-time secret and Remove confirm do not scroll sideways at 375px or 390px

  Scenario: A long word in why a delivery failed is read whole
    Given every delivery failed, saying "refused by gateway_for_outbound_requests_of_the_staging_environment_in_frankfurt"
    When I open the team's webhooks signed in as "octocat"
    And I add the webhook "https://hooks.example.com/long-reason" for "deploy.succeeded"
    And I open the deliveries of "https://hooks.example.com/long-reason"
    Then all of "gateway_for_outbound_requests_of_the_staging_environment_in_frankfurt" can be read at desktop and phone widths
    And nothing scrolls sideways on a phone

  Scenario: A webhook that left an event out says when, on its own row
    Given the webhook "https://hooks.example.com/full" left an event out 3 hours ago
    And the first webhook I add is slow to be answered
    When I open the team's webhooks signed in as "octocat"
    And I add the webhook "https://hooks.example.com/full" for "deploy.succeeded"
    And I add the webhook "https://hooks.example.com/with-room" for "deploy.succeeded"
    Then the webhook "https://hooks.example.com/full" says "An event was left out 3 hours ago: 1,000 deliveries waited for this webhook already. Deliveries says why."
    And the webhook "https://hooks.example.com/with-room" says nothing was left out
    And all of "An event was left out" can be read at desktop and phone widths
    And axe finds nothing wrong at desktop and phone widths
    And nothing scrolls sideways on a phone

  Scenario: An endpoint's deliveries that were refused are read again once "Try again" is pressed
    Given the page's timers run as the scenario says
    And the "endpoint's deliveries" are slow to come
    When I open the team's webhooks signed in as "octocat"
    And I add the webhook "https://hooks.example.com/again" for "deploy.succeeded"
    And I open the deliveries of "https://hooks.example.com/again"
    And the "endpoint's deliveries" are refused, saying "the database did not answer"
    Then I see "the database did not answer"
    And axe finds nothing wrong at desktop and phone widths
    And nothing scrolls sideways on a phone
    When I press "Try again to read the deliveries for https://hooks.example.com/again"
    And the "endpoint's deliveries" come
    Then I see "No deliveries yet"
