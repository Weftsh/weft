Feature: A busy production spreads across the team's servers
  A production whose server stays busy runs its web processes on another of the team's servers too: a spread
  (decision 0178). Its placement stays its home, which builds it and runs its crons, workers and jobs; each spread
  runs only its web processes. Weft's names point at the home and every spread serving, so visitors are shared
  between them, and a router whose own replicas cannot serve a request now sends it on to another of the app's
  servers over the channel between the team's routers. When the app is quiet again its newest spread leaves: the
  names stop pointing at it, it serves whatever still reaches it for ten minutes, and then it stops. Previews and
  private projects never spread, and a server whose agent is from before spreads gets none.

  Background:
    Given the control plane is running
    And I ran `weft projects create shop --repo acme/shop`
    And the repository acme/shop is an app that answers "hello"

  Scenario: A busy server's production spreads to a quiet server, and both serve it
    Given srv_1 with 2048 MB and 2 processors runs shop's production, taking spreads
    And srv_2 with 2048 MB and 2 processors is connected, taking spreads
    And shop used 90% of srv_1's processors in each of the last 15 minutes
    When the autoscaler looks at the pool
    Then `weft activity` says once "spreading shop's production from srv_1 to srv_2"
    And shop's production is served by srv_1 and srv_2
    And `weft servers list` says "shop (spread from srv_1)" under srv_2
    And `weft deployments list shop` says its production is running on srv_1 and srv_2

  Scenario: A spread runs the app's web processes alone, and its crons stay on the home
    Given srv_1 with 2048 MB and 2 processors runs shop's production, taking spreads
    And srv_2 with 2048 MB and 2 processors is connected, taking spreads
    And shop's production spreads to srv_2
    Then srv_2's routing table says it runs shop's production as a spread from srv_1
    And srv_1's routing table says shop's production also runs on srv_2

  Scenario: A request a spread cannot serve yet goes on to the home
    Given srv_1 with 2048 MB and 2 processors runs shop's production, taking spreads
    And srv_2 with 2048 MB and 2 processors is connected, taking spreads
    And shop's production spreads to srv_2, which has not started it yet
    When a visitor asks srv_2's router for shop
    Then srv_1 answers the visitor "hello at /", while srv_2 runs no process of shop's

  Scenario: Visitors reach a server a production spreads to only once it has the app's certificates
    Given srv_1 with 2048 MB and 2 processors runs shop's production, taking spreads
    And srv_2 with 2048 MB and 2 processors is connected, taking spreads
    And I ran `weft domains add shop shop.example.com`
    And srv_1 gets a certificate for shop.example.com
    When shop's production spreads to srv_2, which runs it and has no certificate for it yet
    And a minute passes
    Then shop's visitors are sent to srv_1 alone
    When srv_2 gets a certificate for shop.example.com
    Then shop's production is served by srv_1 and srv_2
    And shop's visitors are sent to srv_1 and srv_2

  Scenario: A quiet app's spread leaves, and stops once nothing can still send to it
    Given srv_1 with 2048 MB and 2 processors runs shop's production, taking spreads
    And srv_2 with 2048 MB and 2 processors is connected, taking spreads
    And shop's production spreads to srv_2
    And shop used 10% of srv_1's processors in each of the last 15 minutes
    And shop used 10% of srv_2's processors in each of the last 15 minutes
    When the autoscaler looks at the pool
    Then `weft activity` says once "shop's production leaves srv_2"
    And shop's production is served by srv_1 and srv_2
    When Weft publishes its names
    And 10 minutes pass
    And Weft takes its moves a step
    Then shop's production is served by srv_1 alone

  Scenario: Draining a server ends its spread, and the app stays at its home
    Given srv_1 with 2048 MB and 2 processors runs shop's production, taking spreads
    And srv_2 with 2048 MB and 2 processors is connected, taking spreads
    And shop's production spreads to srv_2
    When I run `weft servers drain srv_2`
    Then `weft servers list` says "shop (spread from srv_1, leaving)" under srv_2
    And shop's production is served by srv_1 and srv_2
    When Weft publishes its names
    And 10 minutes pass
    And Weft takes its moves a step
    Then shop's production is served by srv_1 alone
    And `weft servers list` says nothing of shop under srv_2

  Scenario: A deploy rolls across a spread production's servers, the spread sending the new revision on until it runs it
    Given srv_1 with 2048 MB and 2 processors runs shop's production, taking spreads
    And srv_2 with 2048 MB and 2 processors is connected, taking spreads
    And shop's production spreads to srv_2
    And srv_2 cannot fetch the repository
    When the repository acme/shop changes to answer "v2"
    And I run `weft deploy shop`
    Then srv_1 answers shop's visitors "v2 at /" from shop's new revision
    And srv_2's router answers shop's visitors "v2 at /", sent on while it runs none of shop's new revision
    And `weft deployments list shop` comes to say "running on srv_1; srv_2 sending on"
    When srv_2 can fetch the repository again
    And 10 minutes pass
    Then srv_2 answers shop's visitors "v2 at /" from shop's new revision
    And the revision before stops on srv_2
    And `weft deployments list shop` comes to say "running on srv_1 and srv_2"

  Scenario: A deploy with more memory gets it on every server its production runs on
    Given srv_1 with 2048 MB and 2 processors runs shop's production, taking spreads
    And srv_2 with 2048 MB and 2 processors is connected, taking spreads
    And shop's production spreads to srv_2
    And `weft servers list` says that srv_1 and srv_2 each set 512 of 2048 MB aside
    And requests for shop keep arriving at srv_1
    And shop's production is to have 1024 MB from its next deploy on
    When I run `weft deploy shop`
    Then srv_1 answers shop's visitors "hello at /" from shop's new revision
    And srv_2 answers shop's visitors "hello at /" from shop's new revision
    And `weft servers list` says that srv_1 and srv_2 each set 1024 of 2048 MB aside
    And shop's production is served by srv_1 and srv_2
    And no request for shop failed

  Scenario: A failed home's production keeps serving on its spread, which becomes its home
    Given srv_1 with 2048 MB and 2 processors runs shop's production, taking spreads
    And srv_2 with 2048 MB and 2 processors is connected, taking spreads
    And srv_3 with 4096 MB and 2 processors is connected, taking spreads
    And shop's production spreads to srv_2
    When srv_1 fails
    And a minute passes
    And Weft looks for failed servers
    Then shop's production is served by srv_2 alone
    And `weft activity` says once "kept shop's production serving on srv_2, its home now: srv_1 stopped answering"
    And srv_2's routing table says it is shop's production's home

  Scenario: A server whose agent is from before spreads gets none, and a busy lone app adds no server for it
    Given srv_1 with 2048 MB and 2 processors runs shop's production, taking spreads
    And srv_2 with 2048 MB and 2 processors is connected
    And shop used 90% of srv_1's processors in each of the last 15 minutes
    When the autoscaler looks at the pool
    Then `weft activity` says nothing of spreading
    And shop's production is served by srv_1 alone

  Scenario: A private project's production never spreads
    Given srv_1 with 2048 MB and 2 processors runs shop's production, taking spreads
    And srv_2 with 2048 MB and 2 processors is connected, taking spreads
    And I ran `weft access private shop on`
    And shop used 90% of srv_1's processors in each of the last 15 minutes
    When the autoscaler looks at the pool
    Then `weft activity` says nothing of spreading
    And shop's production is served by srv_1 alone

  Scenario: A production deployed from a folder never spreads while the team has no bucket
    Given a folder holding an app whose message.txt says "hello at /"
    And srv_1 with 2048 MB and 2 processors runs shop's production, deployed from the folder, taking spreads
    And srv_2 with 2048 MB and 2 processors is connected, taking spreads
    And shop used 90% of srv_1's processors in each of the last 15 minutes
    When the autoscaler looks at the pool
    Then `weft activity` says nothing of spreading
    And shop's production is served by srv_1 alone
