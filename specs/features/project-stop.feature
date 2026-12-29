Feature: Stopping an app
  `weft projects stop shop` ends all of an app: production and previews, web processes, workers, crons and background
  jobs. Its variables, domains and deployments stay, and `weft projects start shop` has it back as it was. It says
  "stopped" only once every server said that nothing of it runs, so the same worker can then start elsewhere. A push
  does not start it, and a deploy somebody asks for does. Only a person or the operator stops or starts a project, never
  an agent token or an app's key (decision 1829).

  Background:
    Given the control plane is running with GitHub sign-in
    And I ran `weft projects create shop --repo acme/shop`
    And I ran `weft env set shop GREETING Acme`
    And the repository acme/shop is an app with a worker, and a cron calling "/api/digest" on "0 8 * * *"
    And a server is connected
    And I ran `weft deploy shop`
    And the server took its next job

  Scenario: An app stops, and starts again with the same deployment and variables
    Then the router on that server answers "shop.weft.test/" with "Acme"
    And shop's worker has said "working for Acme" once
    When I run `weft projects stop shop`
    Then the command succeeds
    And it prints "shop is being stopped by the operator's token: srv_1 has not said yet that nothing of it runs"
    And it prints "Its variables, domains and deployments stay. A push does not start it."
    And the server has ended shop
    And the server runs no processes for shop
    And the router on that server answers "shop.weft.test/" with status 503
    When I run `weft projects stop shop`
    Then the command succeeds
    And it prints "and nothing of it runs. Start it: weft projects start shop"
    When I run `weft projects start shop`
    Then the command succeeds
    And it prints "Started shop."
    And the server runs two processes for shop
    And the router on that server answers "shop.weft.test/" with "Acme"
    And shop's worker has said "working for Acme" twice
    And shop has 1 deployment
    When I run `weft activity`
    Then it prints "the operator's token: projects.stop /v1/projects/shop/stop"
    And it prints "the operator's token: projects.start /v1/projects/shop/start"

  Scenario: Its previews stop and start with it, and nothing is built
    Given I ran `weft deploy shop --branch feature/login`
    And the server took its next job
    Then the router on that server asks for sign-in at "feature-login--shop.preview.test/"
    And the server runs three processes for shop
    When I run `weft projects stop shop`
    Then the server has ended shop
    And the router on that server answers "feature-login--shop.preview.test/" with status 503
    When I run `weft projects start shop`
    Then the server runs three processes for shop
    And the router on that server asks for sign-in at "feature-login--shop.preview.test/"
    And shop has 2 deployments

  Scenario: Starting an app that is not stopped changes nothing
    When I run `weft projects start shop`
    Then the command succeeds
    And it prints "shop is not stopped."
    And the server runs two processes for shop

  Scenario: A cron does not run while its app is stopped, nor afterwards for the time it missed
    Given I ran `weft projects stop shop`
    And the server has ended shop
    When it is 08:00 UTC on the server
    And the server runs its crons
    Then the app was not called at "/api/digest"
    When I run `weft projects start shop`
    Then the server runs two processes for shop
    When it is 08:01 UTC on the server
    And the server runs its crons
    Then the app was not called at "/api/digest"
    When it is 08:00 UTC on the server
    And the server runs its crons
    Then the app was called at "/api/digest" once

  Scenario: A background job waits with all its attempts, and is delivered once the app is started
    Given I ran `weft projects stop shop`
    And the server has ended shop
    And I ran `weft jobs enqueue shop --path /api/email --attempts 1`
    When the server delivers its jobs
    Then the app was sent a job at "/api/email" 0 times
    And `weft jobs list shop` shows "waiting"
    When I run `weft projects start shop`
    Then the server runs two processes for shop
    When the server delivers its jobs
    Then the app was sent a job at "/api/email" 1 time
    And `weft jobs list shop` shows "done"

  Scenario: A push to a stopped app builds nothing
    Given I ran `weft projects stop shop`
    When GitHub delivers a push of "main" at commit "1a2b3c4d5e6f708192a3b4c5d6e7f8091a2b3c4d" to acme/shop
    Then GitHub's delivery is accepted
    And shop has 1 deployment
    And the server has ended shop

  Scenario: A deploy that somebody asks for starts a stopped app
    Given I ran `weft projects stop shop`
    And the server has ended shop
    And I ran `weft deploy shop`
    When the server takes its next job
    Then the server runs two processes for shop
    And the router on that server answers "shop.weft.test/" with "Acme"
    When I run `weft projects start shop`
    Then it prints "shop is not stopped."

  Scenario: A rollback leaves a stopped app stopped
    Given I ran `weft deploy shop`
    And the server took its next job
    And I ran `weft projects stop shop`
    And the server has ended shop
    When I run `weft rollback shop`
    Then the command succeeds
    And production serves deployment 1
    And the server has ended shop
    And the server runs no processes for shop

  Scenario: An agent token neither stops nor starts a project, even one that reaches its production
    Given I made an agent token "release" with `weft tokens create --name release --project shop --reach production`
    When the agent runs `weft projects stop shop`
    Then the command fails with exit code 4
    And it says "only a person or the operator stops or starts a project, never an agent token or an app's key"
    When I run `weft projects stop shop`
    And the agent runs `weft projects start shop`
    Then the command fails with exit code 4
    And it says "only a person or the operator stops or starts a project, never an agent token or an app's key"
    And the server has ended shop

  Scenario: An app's own key neither stops nor starts its project
    When the app runs `weft projects stop shop` with its own key
    Then the command fails with exit code 4
    And it says "only a person or the operator stops or starts a project, never an agent token or an app's key"
    When the app runs `weft projects start shop` with its own key
    Then the command fails with exit code 4
    And it says "only a person or the operator stops or starts a project, never an agent token or an app's key"

  Scenario: Another team's project is not found, as one that does not exist
    Given octocat is a member of another team
    And octocat ran `weft login` and signed in with GitHub in the browser
    Then `weft projects stop shop` with their saved token fails with exit code 5
    And `weft projects start shop` with their saved token fails with exit code 5
    When I run `weft projects stop nope`
    Then the command fails with exit code 5
    And it says "no project called nope"
    When I run `weft projects start nope`
    Then the command fails with exit code 5
    And it says "no project called nope"

  Scenario: A project that is taken down can be stopped, and is not started until it is put back
    Given I ran `weft abuse takedown shop --reason phishing`
    When I run `weft projects stop shop`
    Then the command succeeds
    When I run `weft projects start shop`
    Then the command fails with exit code 4
    And it says "phishing"
    When I run `weft abuse restore shop`
    And I run `weft projects get shop`
    Then it prints "shop is being stopped by the operator's token"
