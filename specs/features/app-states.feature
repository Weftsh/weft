Feature: Which apps run, idle and sleep, and how many more fit
  A frozen preview should never take anyone by surprise. Every surface says which of a project's deployments are
  running, which are idle and when they freeze, and which are frozen until the next visit; and each server says how
  many of its apps run or sleep, and how many more fit in the memory its apps leave free (decision 0097). The router,
  which decides when an app freezes, says what it knows of each app to the agent beside it, which sends it on.

  Background:
    Given the control plane is running
    And I ran `weft projects create shop --repo acme/shop`
    And the repository acme/shop is an app that answers "Hello from the app"
    And a server with 2048 MB is connected
    And I ran `weft bypass create shop`
    And I ran `weft deploy shop --branch feature/login`
    And the server took its next job

  @pending
  Scenario: A preview someone opened is running
    When an agent opens "feature-login--shop.preview.test/" with the bypass token
    And the server next says what its apps are doing
    Then `weft deployments list shop` shows the latest deployment as "running"

  @pending
  Scenario: A preview nobody has opened lately says when it freezes
    When nobody opens anything on the server for 10 minutes
    And the server next says what its apps are doing
    Then `weft deployments list shop` shows the latest deployment as "idle"
    And it prints "idle for 10 minutes: freezes in 5 unless someone opens it"

  @pending
  Scenario: A frozen preview says the next visit wakes it, and runs again once someone opens it
    When nobody opens anything on the server for 16 minutes
    And the server next says what its apps are doing
    Then `weft deployments list shop` shows the latest deployment as "frozen"
    And it prints "frozen: the next visit wakes it"
    When an agent opens "feature-login--shop.preview.test/" with the bypass token
    And the server next says what its apps are doing
    Then `weft deployments list shop` shows the latest deployment as "running"

  @pending
  Scenario: Production stays on, and never says it will freeze
    Given I ran `weft deploy shop`
    And the server took its next job
    When nobody opens anything on the server for 120 minutes
    And the server next says what its apps are doing
    Then `weft deployments list shop` shows the latest deployment as "running"

  @pending
  Scenario: Coding agents read the same states
    When nobody opens anything on the server for 16 minutes
    And the server next says what its apps are doing
    And I run `weft deployments list shop --json`
    Then the deployment of feature/login is "frozen" on srv_1

  @pending
  Scenario: A server that has said nothing for three minutes is not taken at its word
    When nobody opens anything on the server for 16 minutes
    And the server next says what its apps are doing
    And two minutes pass
    And two minutes pass
    And I run `weft deployments list shop --json`
    Then the deployment of feature/login says nothing of its app

  @pending
  Scenario: A server says how many of its apps sleep, and how many more fit
    When nobody opens anything on the server for 16 minutes
    And the server next says what its apps are doing
    And I run `weft servers list`
    Then it prints "shop previews; 1 frozen; room for 3 more productions or 7 more projects' previews"
