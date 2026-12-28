Feature: Idle previews freeze, and wake on the next request
  A preview nobody has opened for a while is frozen, so one small server holds many side projects; the next
  request wakes it and is answered, and production stays on (decision 0017). Each project can say otherwise for
  its previews and for production: idle minutes, never, or the default (decision 0051). While apps run as plain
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

  Scenario: A frozen preview wakes while another deploy on its server waits for its app to listen
    When nobody opens anything on the server for 16 minutes
    Then the server runs no process for shop
    When the repository acme/shop changes to answer "The slow app", once it is let listen
    And I run `weft deploy shop`
    And the server waits for that app to listen
    And an agent opens "feature-login--shop.preview.test/hello" with the bypass token
    Then it gets "Hello from the app at /hello"
    And that app is still waited for, and listens once it is let
    And the server built it and reported back
    And the router on that server answers "shop.weft.test/" with "The slow app at /"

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

  Scenario: A project keeps its previews on
    Given I ran `weft projects update shop --freeze-previews never`
    And the server refreshes its routes
    When nobody opens anything on the server for 120 minutes
    Then the server runs one process for shop

  Scenario: A project freezes its previews sooner than the platform does
    Given I ran `weft projects update shop --freeze-previews 5`
    And the server refreshes its routes
    When nobody opens anything on the server for 6 minutes
    Then the server runs no process for shop

  Scenario: A project lets production freeze, and the next visitor wakes it
    Given I ran `weft deploy shop`
    And the server took its next job
    And I ran `weft projects update shop --freeze-production 30`
    And the server refreshes its routes
    When nobody opens anything on the server for 31 minutes
    Then the server runs no process for shop
    And the router on that server answers "shop.weft.test/" with "Hello from the app at /"
    And the server runs one process for shop

  Scenario: A project says when its apps freeze, and a value it cannot read changes nothing
    When I run `weft projects update shop --freeze-previews 30 --freeze-production soon`
    Then the command fails with exit code 3
    And it says "`soon` is not a number of idle minutes from 1 to 10080, `never` or `default`"
    When I run `weft projects get shop`
    Then it prints "freeze  previews after 15 idle minutes (default); production stays on (default)"
    When I run `weft projects update shop --freeze-previews 30`
    Then it prints "Updated shop: from now"
    And it prints "freeze  previews after 30 idle minutes; production stays on (default)"

  Scenario: A project turns branch previews off and on again
    When I run `weft projects get shop`
    Then it prints "previews  on"
    When I run `weft projects update shop --branch-previews off`
    Then it prints "Updated shop: from now"
    And it prints "previews  off"
    When I run `weft projects update shop --branch-previews on`
    Then it prints "previews  on"
