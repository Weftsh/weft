Feature: Idle previews freeze, and wake on the next request
  A preview nobody has opened for a while is frozen, so one small server holds many side projects; the next
  request wakes it and is answered, and production stays on (decision 0017). While apps run as plain
  processes, frozen means stopped, and woken means started again from the build.

  Background:
    Given the control plane is running
    And I ran `weft projects create shop --repo acme/shop`
    And the repository acme/shop is an app that answers "Hello from the app"
    And a server is connected
    And I ran `weft bypass create shop`
    And I ran `weft deploy shop --branch feature/login`
    And the server took its next job

  Scenario: A preview idle for fifteen minutes is frozen, and the next request wakes it
    When nobody opens anything on the server for 16 minutes
    Then the server runs no process for shop
    When an agent opens "feature-login--shop.preview.test/hello" with the bypass token
    Then it gets "Hello from the app at /hello"
    And the server runs one process for shop

  Scenario: A preview opened within its fifteen minutes stays on
    When nobody opens anything on the server for 10 minutes
    And an agent opens "feature-login--shop.preview.test/" with the bypass token
    And nobody opens anything on the server for 10 minutes
    Then the server runs one process for shop

  Scenario: Production stays on however long nobody opens it
    Given I ran `weft deploy shop`
    And the server took its next job
    When nobody opens anything on the server for 120 minutes
    Then the server runs one process for shop
    And the router on that server answers "shop.weft.test/" with "Hello from the app at /"

  Scenario: A frozen preview stays stopped while the server keeps its apps running
    When nobody opens anything on the server for 16 minutes
    And the server refreshes its routes
    Then the server runs no process for shop
