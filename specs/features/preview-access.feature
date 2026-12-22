Feature: Zero-trust previews
  Every preview request is authenticated and authorized at the router before it reaches or wakes the app.

  Scenario: A visitor outside the allowed GitHub org gets 403 and the app stays frozen
    Given a frozen preview whose project allows the GitHub org "acme"
    When "eve" from the GitHub org "evilcorp" opens it
    Then they get 403
    And the app stays frozen

  Scenario: A member of the allowed org wakes the preview
    Given a frozen preview whose project allows the GitHub org "acme"
    When "ada" from the GitHub org "acme" opens it
    Then the request is held while the app wakes

  Scenario: An anonymous visitor is sent to sign in and the app stays frozen
    Given a frozen preview whose project allows the GitHub org "acme"
    When someone who is not signed in opens it
    Then they are sent to sign in
    And the app stays frozen

  Scenario: A bypass token scoped to previews does not open production
    Given a project that protects production and accepts bypass tokens
    When a bypass token scoped to previews opens production
    Then they get 403
