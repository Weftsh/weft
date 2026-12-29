Feature: An app that goes over its memory says so
  An app may use so much of its server's memory and no more: past it, the kernel stops the app, which can say nothing
  itself. Its log says it was stopped, for which limit, that it is started again and how to give it more; a deploy that
  goes over it before it listens fails with the same reason.

  Background:
    Given the control plane is running
    And I ran `weft projects create shop --repo acme/shop`

  Scenario: An app stopped for going over its memory says so in its log and is started again
    Given the repository acme/shop is an app that answers "hello"
    And a server is connected
    And I ran `weft deploy shop`
    And the server took its next job
    When shop's app takes more memory than it may
    And the server takes its next turn
    Then `weft logs shop` shows "shop's web process went over its 512 MB of memory and was stopped. It is started again. To give it more: `weft projects update shop --memory-production <MB>`, or Settings on the dashboard, and then deploy." from "memory"
    And the router on that server answers "shop.weft.test/" with "hello at /"

  Scenario: The list of deployments says that an app went over its memory, and that it runs again
    Given the repository acme/shop is an app that answers "hello"
    And a server is connected
    And I ran `weft deploy shop`
    And the server took its next job
    When the server takes its next turn
    And shop's app takes more memory than it may
    And the server takes its next turn
    And I run `weft deployments list shop --json`
    Then the deployment of main is "running" on srv_1
    And the deployment of main went over its 512 MB of memory once, just now

  Scenario: After a rollback, the newer build at its branch's address is given more as production is
    Given the repository acme/shop is an app that answers "hello"
    And a server is connected
    And I ran `weft projects update shop --memory-production 256 --memory-previews 128`
    And I ran `weft deploy shop`
    And the server took its next job
    And I ran `weft deploy shop`
    And the server took its next job
    When I run `weft rollback shop`
    And the server takes its next turn
    And shop's app takes more memory than it may
    And the server takes its next turn
    Then `weft logs shop` shows "shop's web process went over its 256 MB of memory and was stopped. It is started again. To give it more: `weft projects update shop --memory-production <MB>`, or Settings on the dashboard, and then deploy." from "memory"
    And `weft logs shop` does not show "--memory-previews"
    When I run `weft projects update shop --memory-production 512`
    And I run `weft deploy shop`
    And the server takes its next job
    And the server takes its next turn
    And shop's app takes more memory than it may
    And the server takes its next turn
    Then `weft logs shop` shows "shop's web process went over its 512 MB of memory and was stopped." from "memory"
    And `weft logs shop` does not show "--memory-previews"

  Scenario: An app that ends for any other reason says nothing of memory
    Given the repository acme/shop is an app that answers "hello"
    And a server is connected
    And I ran `weft deploy shop`
    And the server took its next job
    When the app's process on that server dies
    And the server takes its next turn
    Then the router on that server answers "shop.weft.test/" with "hello at /"
    And `weft logs shop` does not show "memory"

  Scenario: A deploy whose app goes over its memory before it listens fails and says why
    Given the repository acme/shop is an app whose web process says "loading the model" and exits
    And a server is connected
    And each app takes more memory than it may as it starts
    When I run `weft deploy shop`
    And the server takes its next job
    Then the server reported "the web process went over its 512 MB of memory before listening on its PORT"
    And the server reported "loading the model"
    And nothing is in production
