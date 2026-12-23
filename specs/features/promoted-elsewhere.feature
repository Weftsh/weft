Feature: Production goes on being served until its server has the build
  Promoting a preview builds it again as production's first, on production's server (decision 0248). A promote of one of
  production's own, or a rollback, points production at another deployment. Where production's server has that deployment's
  build, it serves it at once. Where it does not (an older deployment whose build the server has since removed, a
  preview promoted before decision 0248), it builds it first, and until that build is ready and answering, the deployment it
  served a moment before goes on being served there, by its own processes, and by the project's rules as they are now
  (decision 0036).

  Background:
    Given the control plane is running
    And I ran `weft projects create shop --repo acme/shop`
    And the repository acme/shop is an app that answers "hello"
    And srv_1 with 2048 MB runs shop's production
    And srv_2 with 2048 MB is connected
    And I ran `weft servers label srv_1 prod`
    And I ran `weft servers label srv_2 preview`
    And the repository acme/shop changes to answer "v2"

  Scenario: A preview built on another server is promoted, and no visitor is turned away
    Given shop's preview of feature/login runs on srv_2
    And requests for shop keep arriving at srv_1
    When I promote deployment 2
    Then it prints "building feature/login again as production's"
    And srv_1 answers shop's visitors "v2 at /" from shop's new revision
    And every request for shop was answered, "hello at /" and then "v2 at /"

  Scenario: A build that fails there is said, with the deployment served meanwhile, and production moves over once it can
    Given shop's preview of feature/login runs on srv_2
    And requests for shop keep arriving at srv_1
    And srv_1 cannot fetch the repository
    When production is pointed at deployment 2 itself, as before decision 0248
    Then `weft deployments list shop` comes to say "srv_1 could not build it and tries again"
    And `weft deployments list shop` says srv_1 goes on serving deployment 1
    And `weft activity` says once "srv_1 could not build"
    When srv_1 can fetch the repository again
    And 10 minutes pass
    Then srv_1 answers shop's visitors "v2 at /" from shop's new revision
    And every request for shop was answered, "hello at /" and then "v2 at /"

  Scenario: One promoted again before its failed build is tried again is not said to be building
    Given shop's preview of feature/login runs on srv_2
    And srv_1 cannot fetch the repository
    When production is pointed at deployment 2 itself, as before decision 0248
    Then `weft deployments list shop` comes to say "srv_1 could not build it and tries again"
    When I run `weft rollback shop`
    Then it prints "shop now serves"
    When srv_1 can fetch the repository again
    And production is pointed at deployment 2 itself, as before decision 0248
    Then `weft deployments list shop` comes to say "srv_1 could not build it and tries again"
    When 10 minutes pass
    Then srv_1 answers shop's visitors "v2 at /" from shop's new revision

  Scenario: What is served meanwhile keeps to the project's rules as they are now
    Given shop's preview of feature/login runs on srv_2
    And srv_1 cannot fetch the repository
    When production is pointed at deployment 2 itself, as before decision 0248
    Then `weft deployments list shop` comes to say "srv_1 could not build it and tries again"
    And srv_1 answers shop's visitors with status 200
    When I run `weft access private shop on`
    Then srv_1 comes to answer shop's visitors with status 404

  Scenario: A rollback to a deployment its server still has is served at once
    When I run `weft deploy shop`
    Then srv_1 answers shop's visitors "v2 at /" from shop's new revision
    When I run `weft rollback shop`
    Then srv_1 answers shop's visitors "hello at /" from shop's new revision
    And srv_1 built each of shop's deployments once
