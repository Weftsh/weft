Feature: Apps are placed on servers
  One app runs on one server: a project's production is one app, its previews another. Weft places each app
  on the server with the most free memory when it is first built, builds and serves it only there from then
  on, and shows which server holds what. A team adds servers, and may say what each takes (prod, preview,
  build); it never says where an app goes.

  Background:
    Given the control plane is running
    And I ran `weft projects create shop --repo acme/shop`
    And the repository acme/shop builds with "mkdir -p out && echo built > out/index.html" into "out"

  Scenario: An app goes to the server with the most free memory
    Given a server with 2048 MB is connected
    And another server, srv_big, with 8192 MB calls in
    When I run `weft deploy shop`
    And srv_big asks for work
    And the server takes its next job
    Then srv_big is given the build of shop
    And the server had nothing to do
    And `weft servers list` shows "shop" on srv_big

  Scenario: An app stays on its server, and only that server routes to it
    Given a server with 2048 MB is connected
    And I ran `weft deploy shop`
    And the server took its next job
    And another server, srv_big, with 65536 MB calls in
    When I run `weft deploy shop`
    And srv_big asks for work
    And the server takes its next job
    Then srv_big is given nothing
    And the server built it and reported back
    And `weft servers list` shows "shop" on srv_1
    And the routes for srv_big send nothing to shop.weft.test
    And the router on that server answers "shop.weft.test/" with "built"

  Scenario: Previews are an app of their own, placed apart from production
    Given a server with 2048 MB is connected
    And I ran `weft deploy shop`
    And the server took its next job
    And another server, srv_big, with 8192 MB calls in
    When I run `weft deploy shop --branch feature/login`
    And srv_big asks for work
    Then srv_big is given the build of shop
    And `weft servers list` shows "shop previews" on srv_big

  Scenario: A server labelled for previews takes no production app
    Given a server with 2048 MB is connected
    And the server took its next job
    And another server, srv_big, with 65536 MB calls in
    And I ran `weft servers label srv_big preview`
    When I run `weft deploy shop`
    And srv_big asks for work
    And the server takes its next job
    Then srv_big is given nothing
    And the server built it and reported back
    And `weft servers list` shows "shop" on srv_1

  Scenario: A label placement does not read is refused
    Given a server with 2048 MB is connected
    And the server took its next job
    When I run `weft servers label srv_1 gpu`
    Then the command fails with exit code 3
    And it says "`gpu` is not a server label"
