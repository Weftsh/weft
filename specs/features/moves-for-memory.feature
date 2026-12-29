Feature: An app that needs more memory than its server has moves to one that has it
  An app gets the memory its project says when it is next deployed (decision 0257). Where the server it runs on has too
  little left, the deploy waits while the app moves, as it does when a server is drained (`moves.feature`), to another of
  its team's servers that has room, and then runs there. Until then the version that runs goes on answering. Where no
  server will do, or the move cannot be made, the app stays where it is. (`specs/tla/AppMemory.tla`)

  Background:
    Given the control plane is running
    And I ran `weft projects create shop --repo acme/shop`
    And the repository acme/shop is an app that answers "hello"

  Scenario: An app set to more than its server has left moves, is deployed there, and answers all along
    Given srv_1 with 1024 MB runs shop's production
    And srv_2 with 4096 MB is connected
    And requests for shop keep arriving at srv_1
    And shop's production is set to 2048 MB
    And the repository acme/shop changes to answer "something newer"
    When I run `weft deploy shop`
    And Weft takes its moves a step
    Then every request for shop was answered, "hello at /" and then "something newer at /"
    And `weft servers list` shows "shop" on srv_2
    And `weft servers list` shows 2048/4096 MB set aside on srv_2
    And `weft servers list` shows srv_1 as "online", running nothing
    And `weft servers list` shows 0/1024 MB set aside on srv_1
    When I run `weft activity`
    Then it prints "moving shop's production from srv_1 to srv_2"
    And it prints "its next deploy needs 2048 MB, and srv_1 has room for 1024 MB"

  Scenario: No server has room, so nothing moves, the deploy waits, and the version that runs answers
    Given srv_1 with 1024 MB runs shop's production
    And srv_2 with 1024 MB is connected
    And requests for shop keep arriving at srv_1
    And shop's production is set to 2048 MB
    When I run `weft deploy shop`
    And Weft takes its moves a step
    Then srv_1 is "online", and no app moves
    And `weft deployments list shop` says "shop needs 2048 MB"
    And shop's production is still served by srv_1
    And no request for shop failed

  Scenario: A deploy that waits for more memory than any server has says so at once, also while a move is under way
    Given srv_1 with 1024 MB runs shop's production
    And srv_2 with 4096 MB is connected
    And shop's production is set to 2048 MB
    And I ran `weft deploy shop`
    When Weft takes its moves a step
    Then shop's production is served by srv_2
    Given shop's production is set to 8192 MB
    When I run `weft deploy shop --dry-run`
    Then it prints "shop needs 8192 MB, and no server has that much free (the most is 1024 MB on srv_1): lower its memory, or connect a server"
    Given I ran `weft deploy shop`
    Then `weft deployments list shop` says "shop needs 8192 MB, and no server has that much free (the most is 1024 MB on srv_1): lower its memory, or connect a server"
    And `weft servers list` says "moving shop from srv_1 to srv_2: srv_1 forwards its requests until its names point at srv_2" under srv_1 and srv_2

  Scenario: An app does not move to a server whose agent is from before an app could have its own memory
    Given srv_1 with 1024 MB runs shop's production
    And srv_2 with 4096 MB calls in, its agent from before an app's memory
    And shop's production is set to 2048 MB
    When I run `weft deploy shop`
    And Weft takes its moves a step
    Then srv_1 is "online", and no app moves
    And shop's production is still served by srv_1
    When srv_2 with 4096 MB calls in, its agent one that takes an app's memory
    And Weft takes its moves a step
    Then `weft servers list` says "moving shop from srv_1 to srv_2: srv_2 is getting its build" under srv_1 and srv_2

  Scenario: An app that such a server would hold is told to update its agent, however small the servers Weft makes are
    Given srv_1 with 1024 MB runs shop's production
    And I ran `weft clouds connect hetzner --region fsn1 --max-servers 3` with the hetzner token "provider-token"
    And I ran `weft servers create hetzner`
    And the server Weft made with 3900 MB calls in, its agent one that takes an app's memory
    And srv_2 with 16384 MB calls in, its agent from before an app's memory
    And shop's production is set to 8192 MB
    When I run `weft deploy shop --dry-run`
    Then it prints "shop needs 8192 MB, and the only server with that much free, srv_2, has an agent from before an app could have its own memory: update that agent, lower shop's memory, or connect a server"
    Given I ran `weft deploy shop`
    Then `weft deployments list shop` says "shop needs 8192 MB, and the only server with that much free, srv_2, has an agent from before an app could have its own memory: update that agent, lower shop's memory, or connect a server"

  Scenario: An app is not told to update the agent of a server that has another kind of processor too
    Given srv_1 with 1024 MB runs shop's production
    And I ran `weft clouds connect hetzner --region fsn1 --max-servers 3` with the hetzner token "provider-token"
    And I ran `weft servers create hetzner`
    And the server Weft made with 3900 MB calls in, its agent one that takes an app's memory
    And srv_2 has another kind of processor than srv_1
    And srv_2 with 16384 MB calls in, its agent from before an app's memory
    And shop's production is set to 8192 MB
    When I run `weft deploy shop --dry-run`
    Then it prints "shop needs 8192 MB, and the servers Weft makes in this account have 3900 MB: lower its memory, or pick a larger size"
    And it does not print "update that agent"

  Scenario: A server whose agent is to be updated is not called the only one with room where another has it too
    Given srv_1 with 1024 MB runs shop's production
    And srv_2 has another kind of processor than srv_1
    And srv_2 with 16384 MB calls in, its agent from before an app's memory
    And srv_3 with 16384 MB calls in, its agent from before an app's memory
    And shop's production is set to 8192 MB
    When I run `weft deploy shop --dry-run`
    Then it prints "shop needs 8192 MB, and srv_3, which has that much free, has an agent from before an app could have its own memory: update that agent, lower shop's memory, or connect a server"
    And it does not print "the only server"

  Scenario: A production whose custom domain is an A record stays, until the domain is gone
    Given srv_1 with 1024 MB runs shop's production
    And srv_2 with 4096 MB is connected
    And I ran `weft domains add shop example.com`
    And shop's production is set to 2048 MB
    When I run `weft deploy shop`
    And Weft takes its moves a step
    Then srv_1 is "online", and no app moves
    And shop's production is still served by srv_1
    Given I ran `weft domains remove shop example.com`
    When Weft takes its moves a step
    Then shop's production is served by srv_2

  Scenario: An app deployed from a folder stays until the team has a bucket that holds its build, and then moves
    Given a folder holding an app whose message.txt says "hello at /"
    And srv_1 with 1024 MB runs shop's production, deployed from the folder
    And srv_2 with 4096 MB is connected
    And requests for shop keep arriving at srv_1
    And shop's production is set to 2048 MB
    When I run `weft deploy shop --folder .`
    And Weft takes its moves a step
    Then srv_1 is "online", and no app moves
    And shop's production is still served by srv_1
    Given a bucket "acme-weft" that the key "AKIAACME" opens with the secret "s3cr3t-acme"
    And I ran `weft storage connect --endpoint https://s3.eu-central-1.amazonaws.com --region eu-central-1 --bucket acme-weft --access-key-id AKIAACME` with the secret "s3cr3t-acme"
    When Weft takes its moves a step
    Then srv_1 is "online", and no app moves
    When I run `weft activity`
    Then it does not print "moving shop's production"
    When 2 minutes pass for Weft and its servers
    Then the bucket "acme-weft" comes to hold shop's build
    When Weft takes its moves a step
    Then shop's production is served by srv_2
    And `weft servers list` shows 2048/4096 MB set aside on srv_2
    And no request for shop failed

  Scenario: The server with room cannot stage the build, so the app goes on where it was and is not sent there again
    Given srv_1 with 1024 MB runs shop's production
    And srv_2 with 4096 MB is connected
    And srv_2 cannot fetch the repository
    And requests for shop keep arriving at srv_1
    And shop's production is set to 2048 MB
    When I run `weft deploy shop`
    And Weft takes its moves a step
    Then `weft activity` says the move of shop to srv_2 stopped, and why
    When srv_2 can fetch the repository again
    And Weft takes its moves a step
    Then srv_1 is "online", and no app moves
    And shop's production is still served by srv_1
    And no request for shop failed

  Scenario: The server with room goes away before the switch, so the app goes on where it was and is not sent there again
    Given srv_1 with 1024 MB runs shop's production
    And srv_2 with 4096 MB calls in, its agent one that takes an app's memory
    And requests for shop keep arriving at srv_1
    And shop's production is set to 2048 MB
    When I run `weft deploy shop`
    And Weft takes its moves a step
    Then `weft servers list` says "moving shop from srv_1 to srv_2: srv_2 is getting its build" under srv_1 and srv_2
    When a minute passes
    And Weft takes its moves a step
    And I run `weft activity`
    Then it prints "stopped moving shop's production to srv_2: it stays on srv_1"
    And it prints "srv_2 stopped calling in"
    When srv_2 with 4096 MB calls in, its agent one that takes an app's memory
    And Weft takes its moves a step
    Then srv_1 is "online", and no app moves
    And shop's production is still served by srv_1
    And no request for shop failed
