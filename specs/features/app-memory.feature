Feature: A person says how much memory an app gets
  A project says how many megabytes each running instance of its production and of its previews gets, from 128, or leaves
  it to Weft: 512 for production, 256 for a preview (decision 0257). That much is set aside for the app on its server, and
  each of its processes is held to it. A change holds from the app's next deploy. An amount that none of the team's servers
  has is refused.

  Background:
    Given the control plane is running
    And I ran `weft projects create shop --repo acme/shop`
    And the repository acme/shop is an app that answers "hello"

  Scenario: Production gets less memory from its next deploy, and the project says so before and after
    Given a server with 2048 MB is connected
    And I ran `weft deploy shop`
    And the server took its next job
    When I run `weft projects get shop`
    Then it prints "Memory: production 512 MB, previews 256 MB"
    When I run `weft projects update shop --memory-production 128`
    Then it prints "Updated shop: from its next deploy"
    And it prints "Memory: production 128 MB from its next deploy (512 MB now), previews 256 MB"
    When I run `weft servers list`
    Then it prints "512/2048 MB"
    When I run `weft deploy shop`
    And the server takes its next job
    And I run `weft projects get shop`
    Then it prints "Memory: production 128 MB, previews 256 MB"
    When I run `weft servers list`
    Then it prints "128/2048 MB"
    And the router on that server answers "shop.weft.test/" with "hello at /"

  Scenario: The activity log says what both were and what both are
    When I run `weft projects update shop --memory-production 1024 --memory-previews 128`
    And I run `weft activity`
    Then it prints "memory was production 512 MB (default), previews 256 MB (default); now production 1024 MB, previews 128 MB"

  Scenario: An app goes back to what Weft gives it
    Given a server with 2048 MB is connected
    And I ran `weft projects update shop --memory-production 1024 --memory-previews 128`
    And I ran `weft deploy shop`
    And the server took its next job
    When I run `weft projects update shop --memory-production default --memory-previews default`
    Then it prints "Memory: production 512 MB from its next deploy (1024 MB now), previews 256 MB"
    When I run `weft deploy shop`
    And the server takes its next job
    And I run `weft servers list`
    Then it prints "512/2048 MB"

  Scenario Outline: What is no amount of memory is refused, and nothing else of the request is changed
    When I run `weft projects update shop --root-directory web --memory-previews 512 --memory-production <amount>`
    Then the command fails with exit code 3
    And it says "`<amount>` is not an amount of memory Weft gives an app: a whole number of megabytes from 128 to 65536, or `default`"
    When I run `weft projects get shop`
    Then it prints "Memory: production 512 MB, previews 256 MB"
    And it prints "root    (the repository's root)"

    Examples:
      | amount |
      | 64     |
      | 128.5  |
      | 1GB    |

  Scenario: More than any of the team's servers has is refused, and nothing else of the request is changed
    Given another server, srv_1, with 2048 MB calls in
    And another server, srv_2, with 3900 MB calls in
    And I ran `weft servers label srv_2 preview`
    When I run `weft projects update shop --root-directory web --memory-previews 128 --memory-production 8192`
    Then the command fails with exit code 3
    And it says "8192 MB is more than any of your servers has (the largest, srv_2, has 3900 MB)"
    When I run `weft projects get shop`
    Then it prints "Memory: production 512 MB, previews 256 MB"
    And it prints "root    (the repository's root)"
    When I run `weft projects update shop --memory-production 3900`
    Then the command succeeds

  Scenario: Any amount may be set while the team has no server
    When I run `weft projects update shop --memory-production 65536`
    Then it prints "Memory: production 65536 MB, previews 256 MB"

  Scenario: An app of 128 MB is placed on a server where one of 512 does not fit
    Given a server with 712 MB is connected
    And I ran `weft projects create blog --repo acme/shop`
    And I ran `weft deploy blog`
    And the server took its next job
    When I run `weft deploy shop`
    And the server takes its next job
    Then the server had nothing to do
    And `weft servers list` shows "shop" on no server
    When I run `weft projects update shop --memory-production 128`
    And the server takes its next job
    Then the server built it and reported back
    And `weft servers list` shows "shop" on srv_1
    When I run `weft servers list`
    Then it prints "640/712 MB"

  Scenario: A server whose agent is from before memory settings is named, with what to do
    Given another server, srv_1, with 2048 MB calls in
    And I ran `weft deploy shop`
    When srv_1 asks for work
    Then srv_1 is given the build of shop
    When I run `weft projects update shop --memory-production 128`
    Then it prints "Memory: production 512 MB: srv_1's agent is from before memory settings. Update it, then deploy; previews 256 MB"

  Scenario: A server that production is spread to is named too, where its agent is from before memory settings
    Given a server with 2048 MB is connected
    And I ran `weft deploy shop`
    And the server took its next job
    And srv_2 with 2048 MB calls in, its agent from before an app's memory
    And shop's production is spread to srv_2, which calls in and does nothing else
    When I run `weft projects update shop --memory-production 128`
    Then it prints "Memory: production 128 MB from its next deploy (512 MB now): srv_2 serves it at 512 MB, as its agent is from before memory settings. Update it, then deploy; previews 256 MB"
    When I run `weft deploy shop`
    And the server takes its next job
    And I run `weft projects get shop`
    Then it prints "Memory: production 128 MB: srv_2 serves it at 512 MB, as its agent is from before memory settings. Update it, then deploy; previews 256 MB"

  Scenario: A rollback keeps the memory production has
    Given a server with 2048 MB is connected
    And I ran `weft deploy shop`
    And the server took its next job
    And I ran `weft projects update shop --memory-production 128`
    And I ran `weft deploy shop`
    And the server took its next job
    When I run `weft rollback shop`
    Then the command succeeds
    When I run `weft projects get shop`
    Then it prints "Memory: production 128 MB, previews 256 MB"
    When I run `weft servers list`
    Then it prints "128/2048 MB"

  Scenario: The list of deployments says which are held to production's memory, the newest build that a rollback left too
    Given a server with 2048 MB is connected
    And I ran `weft deploy shop`
    And the server took its next job
    And I ran `weft deploy shop`
    And the server took its next job
    And I ran `weft deploy shop --branch feature/login`
    And the server took its next job
    And I ran `weft rollback shop`
    When I run `weft deployments list shop --json`
    Then every listed deployment of main runs as production, and only one is production's
    And no listed deployment of feature/login runs as production

  Scenario: The list of deployments says that an app went over its memory, and the command that gives it more
    Given a server with 2048 MB is connected
    And I ran `weft deploy shop`
    And the server took its next job
    And I ran `weft deploy shop`
    And the server took its next job
    And I ran `weft deploy shop --branch feature/login`
    And the server took its next job
    When 4 minutes pass
    And srv_1 says that shop's production went over 512 MB 4 minutes ago, 3 times in 24 hours
    And I run `weft deployments list shop`
    Then it prints "went over its 512 MB of memory 4 minutes ago and was started again (3 times in the last 24 hours). To give it more: `weft projects update shop --memory-production <MB>`, then `weft deploy shop`"
    When srv_1 says that shop's preview of feature/login went over 256 MB 1 minutes ago, 1 times in 24 hours
    And I run `weft deployments list shop`
    Then it prints "went over its 256 MB of memory 1 minute ago and was started again. To give it more: `weft projects update shop --memory-previews <MB>`, then `weft deploy shop --branch feature/login`"
    When I run `weft rollback shop`
    And srv_1 says that shop's newest build of main went over 512 MB 0 minutes ago, 2 times in 24 hours
    And I run `weft deployments list shop`
    Then it prints "went over its 512 MB of memory just now and was started again (2 times in the last 24 hours). To give production's next deploys more: `weft projects update shop --memory-production <MB>`"

  Scenario: What the list says to do for a promoted preview leaves its code in production, whatever its branch has by now
    Given a server with 2048 MB is connected
    And I ran `weft deploy shop`
    And the server took its next job
    When the repository acme/shop changes to answer "the promoted code"
    And I run `weft deploy shop --branch feature/login`
    And the server takes its next job
    And I promote deployment 2
    And the server takes its next job
    And the repository acme/shop changes to answer "something newer"
    And srv_1 says that shop's production went over 512 MB 4 minutes ago, 1 times in 24 hours
    And I run `weft deployments list shop`
    Then it prints "To give it more: `weft projects update shop --memory-production <MB>`, then `weft deploy shop --branch feature/login --commit 0000000000000000000000000000000000000002` and, once that is ready, `weft promote shop <its id>`"
    When I run `weft projects update shop --memory-production 1024`
    And I run `weft deploy shop --branch feature/login --commit 0000000000000000000000000000000000000002`
    And the server takes its next job
    And I promote deployment 4
    And the server takes its next job
    Then production serves deployment 5
    And the router on that server answers "shop.weft.test/" with "the promoted code at /"
    When I run `weft projects get shop`
    Then it prints "Memory: production 1024 MB, previews 256 MB"

  Scenario: What the list says to do for a preview that production serves since before decision 0248 leaves its code there
    Given a server with 2048 MB is connected
    And I ran `weft deploy shop`
    And the server took its next job
    When the repository acme/shop changes to answer "the promoted code"
    And I run `weft deploy shop --branch feature/login`
    And the server takes its next job
    And production is pointed at deployment 2 itself, as before decision 0248
    And the repository acme/shop changes to answer "something newer"
    And srv_1 says that shop's production went over 512 MB 4 minutes ago, 1 times in 24 hours
    And I run `weft deployments list shop`
    Then it prints "To give it more: `weft projects update shop --memory-production <MB>`, then `weft deploy shop --branch feature/login --commit 0000000000000000000000000000000000000002` and, once that is ready, `weft promote shop <its id>`"
    When I run `weft projects update shop --memory-production 1024`
    And I run `weft deploy shop --branch feature/login --commit 0000000000000000000000000000000000000002`
    And the server takes its next job
    And I promote deployment 3
    And the server takes its next job
    Then production serves deployment 4
    And the router on that server answers "shop.weft.test/" with "the promoted code at /"
    When I run `weft projects get shop`
    Then it prints "Memory: production 1024 MB, previews 256 MB"

  Scenario: What the list says to do for production of a branch that is the production branch no more leaves its code there
    Given a server with 2048 MB is connected
    When the repository acme/shop changes to answer "the code of main"
    And I run `weft deploy shop`
    And the server takes its next job
    And I run `weft projects update shop --production-branch develop`
    And the repository acme/shop changes to answer "something newer"
    And srv_1 says that shop's production went over 512 MB 4 minutes ago, 1 times in 24 hours
    And I run `weft deployments list shop`
    Then it prints "To give it more: `weft projects update shop --memory-production <MB>`, then `weft deploy shop --branch main --commit 0000000000000000000000000000000000000002` and, once that is ready, `weft promote shop <its id>`"
    When I run `weft projects update shop --memory-production 1024`
    And I run `weft deploy shop --branch main --commit 0000000000000000000000000000000000000002`
    And the server takes its next job
    And I promote deployment 2
    And the server takes its next job
    Then production serves deployment 3
    And the router on that server answers "shop.weft.test/" with "the code of main at /"
    When I run `weft projects get shop`
    Then it prints "Memory: production 1024 MB, previews 256 MB"

  Scenario: Under a build that production has left for a promoted preview the list names no deploy, which would replace that
    Given a server with 2048 MB is connected
    And I ran `weft deploy shop`
    And the server took its next job
    When the repository acme/shop changes to answer "the promoted code"
    And I run `weft deploy shop --branch feature/login`
    And the server takes its next job
    And I promote deployment 2
    And the server takes its next job
    And srv_1 says that shop's newest build of main went over 512 MB 4 minutes ago, 1 times in 24 hours
    And I run `weft deployments list shop`
    Then it prints "To give production's next deploys more: `weft projects update shop --memory-production <MB>`"
    And it does not print "weft deploy shop"
    When I run `weft projects update shop --memory-production 1024`
    Then production serves deployment 3
    And the router on that server answers "shop.weft.test/" with "the promoted code at /"

  Scenario: What the list says to do for a folder's deploy names the folder, not the repository
    Given a server with 2048 MB is connected
    And a folder holding an app whose message.txt says "from my laptop"
    When I run `weft deploy shop --folder .` in the folder
    And the server takes its next job
    And srv_1 says that shop's production went over 512 MB 4 minutes ago, 1 times in 24 hours
    And I run `weft deployments list shop`
    Then it prints "To give it more: `weft projects update shop --memory-production <MB>`, then `weft deploy shop --folder <folder>`"
    When I run `weft projects update shop --memory-production 1024`
    And I run `weft deploy shop --folder .` in the folder
    And the server takes its next job
    Then the router on that server answers "shop.weft.test/" with "from my laptop"
    When I run `weft projects get shop`
    Then it prints "Memory: production 1024 MB, previews 256 MB"

  Scenario: A preview promoted to production gets production's memory, not the previews'
    Given a server with 2048 MB is connected
    And I ran `weft projects update shop --memory-production 1024 --memory-previews 128`
    And I ran `weft deploy shop`
    And the server took its next job
    And I ran `weft deploy shop --branch feature/login`
    And the server took its next job
    When I run `weft servers list`
    Then it prints "1152/2048 MB"
    When I promote deployment 2
    And the server takes its next job
    And I run `weft projects get shop`
    Then it prints "Memory: production 1024 MB, previews 128 MB"
    When I run `weft servers list`
    Then it prints "1152/2048 MB"

  Scenario: A token that reaches the previews alone does not set it
    Given I made an agent token "claude" with `weft tokens create --name claude --project shop`
    When the agent runs `weft projects update shop --memory-previews 128`
    Then the command fails with exit code 4
    When I run `weft projects get shop`
    Then it prints "Memory: production 512 MB, previews 256 MB"
