Feature: An answer says how long it took
  Every answer of an operation to a caller the control plane knows says how long it took in all, and how much of that was
  waiting for the database, in the `Server-Timing` header that a browser's network panel shows. Where the operator set a
  PostHog key, the operation's event carries the same numbers, so that whoever runs the control plane finds which calls
  are slow for their slowest visitors (decision 0028). A stranger is told nothing of how long a refusal took.

  Background:
    Given the control plane is running
    And I ran `weft projects create shop --repo acme/shop`

  Scenario: Whoever is signed in sees how long a call took and how much of it was the database
    When a program with my token asks for `/v1/projects/shop`
    Then the answer says how long it took and how long it waited for the database

  Scenario: What was not found took its time too
    When a program with my token asks for `/v1/projects/blog`
    Then the answer says how long it took and how long it waited for the database

  Scenario: A stranger is not told how long the refusal took
    When a program with no token asks for `/v1/projects/shop`
    Then the answer does not say how long it took

  Scenario: Whoever runs the control plane is sent each operation's times
    Given the control plane sends its errors to PostHog
    When a program with my token asks for `/v1/projects/shop`
    Then PostHog has "projects.get" with the times the answer says
