Feature: Deleting a project
  A project that is no longer wanted is deleted with `weft projects delete`, or `DELETE /v1/projects/{name}`.
  Everything kept for it goes with it: its deployments, variables, custom domains, logs and the rest, and the
  agent tokens made for it. Its servers stop its apps, frozen ones too, stop routing to it, and get back the
  memory it reserved on them. Its name is free again for a new project. Only a person or the operator deletes a
  project, never an agent token, even one that reaches its production (decision 0193).

  Background:
    Given the control plane is running

  Scenario: A deleted project is gone, and its name is free again
    Given I ran `weft projects create shop --repo acme/shop`
    When I run `weft projects delete shop`
    Then the command succeeds
    And it prints "Deleted shop."
    When I run `weft projects get shop`
    Then the command fails with exit code 5
    And it says "no project called shop"
    When I run `weft projects list`
    Then it does not print "shop"
    When I run `weft projects create shop --repo acme/other`
    Then the command succeeds

  Scenario: Deleting a project that is not there says so
    When I run `weft projects delete nope`
    Then the command fails with exit code 5
    And it says "no project called nope"

  Scenario: An agent says what deleting did, as JSON
    Given I ran `weft projects create shop --repo acme/shop`
    And I ran `weft domains add shop www.shop.example`
    When I run `weft --json projects delete shop`
    Then the command succeeds
    And it prints JSON saying "shop" was deleted, with the domain "www.shop.example"

  Scenario: A deleted project stops serving, its app stops, and its server gets its memory back
    Given I ran `weft projects create shop --repo acme/shop`
    And the repository acme/shop is an app that answers "<h1>Shop</h1>"
    And a server is connected
    And I ran `weft deploy shop`
    And the server took its next job
    Then the router on that server answers "shop.weft.test/" with "<h1>Shop</h1> at /"
    And the server runs one process for shop
    And `weft servers list` shows "shop" on srv_1
    When I run `weft projects delete shop`
    Then the command succeeds
    And the deleted project's server takes another turn
    And the router on that server answers "shop.weft.test/" with status 404
    And the server runs no process of prj_1
    And `weft servers list` no longer shows "shop"

  Scenario: A deleted project's frozen preview is forgotten, and its server runs nothing of it
    Given I ran `weft projects create shop --repo acme/shop`
    And the repository acme/shop is an app that answers "Hello from the app"
    And a server is connected
    And I ran `weft deploy shop --branch feature/login`
    And the server took its next job
    And nobody opens anything on the server for 16 minutes
    Then the server runs no process for shop
    When I run `weft projects delete shop`
    Then the command succeeds
    And the deleted project's server takes another turn
    And the server keeps nothing frozen of prj_1
    And the router on that server answers "feature-login--shop.preview.test/" with status 404

  Scenario: An agent token never deletes a project, even one that reaches its production
    Given I ran `weft projects create shop --repo acme/shop`
    And I made an agent token "release" with `weft tokens create --name release --project shop --reach production`
    When the agent runs `weft projects delete shop`
    Then the command fails with exit code 4
    When I run `weft projects get shop`
    Then the command succeeds

  Scenario: An agent token made for a deleted project does not reach a new project given its name
    Given I ran `weft projects create shop --repo acme/shop`
    And I made an agent token "claude" with `weft tokens create --name claude --project shop --reach production`
    And I ran `weft projects delete shop`
    And I ran `weft projects create shop --repo acme/other`
    When the agent runs `weft deployments list shop`
    Then the command fails with exit code 4

  Scenario: A server is drained though a request under way places a project of its that was just deleted
    Given I ran `weft projects create docs --repo acme/docs`
    And I ran `weft projects create shop --repo acme/shop`
    And the repository acme/shop is an app that answers "hello"
    And srv_1 with 1024 MB runs shop's production
    And srv_2 with 1024 MB is connected
    When I run `weft projects delete docs`
    And a request that read docs before it was deleted places prj_1 on srv_1
    And I run `weft servers drain srv_1`
    Then the command succeeds
    And it prints "Moving shop from srv_1 to srv_2."
    And shop's production is served by srv_2
