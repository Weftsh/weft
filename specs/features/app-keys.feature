Feature: Production's app key
  Production's app holds a key of its own, `WEFT_TOKEN`, with which it queues its background jobs and keeps its files
  (decisions 0057 and 0058). A key that leaked is rotated alone: from the answer on, the old key is refused,
  production is deployed again so that its app is given the new one, and nothing else of the project changes
  (decision 0187). A preview that is promoted is built again as production's, so production never holds the key every
  preview holds (decision 0248).

  Background:
    Given the control plane is running
    And I ran `weft projects create shop --repo acme/shop`
    And the repository acme/shop is an app that queues jobs
    And a server is connected
    And I ran `weft deploy shop`
    And the server took its next job

  Scenario: A rotated key is refused at once, and production is deployed again with the new one
    When I run `weft app-key rotate shop`
    Then it prints "shop's production key (WEFT_TOKEN) was rotated"
    And the key production's first build was given is refused with status 401 when it queues a job for shop
    When the server takes its next job
    And the app queues a job for "/api/email" with {"to":"ada"}
    And the server delivers its jobs
    Then the app was sent {"to":"ada"} at "/api/email" as "weft-jobs/1.0" with its own key
    And `weft app-key show shop` shows "holds the key now in use"

  Scenario: A job queued before the rotation still reaches the app
    Given I ran `weft jobs enqueue shop --path /api/email`
    When I run `weft app-key rotate shop`
    And the server delivers its jobs
    Then the app was sent a job at "/api/email" 1 time
    And `weft jobs list shop` shows "done"

  Scenario: Production rolled back to a build from before the rotation is told it holds a refused key
    Given I ran `weft app-key rotate shop`
    And the server took its next job
    When I run `weft rollback shop`
    Then `weft app-key show shop` shows "holds a key rotated since"

  Scenario: A token that reaches only previews cannot rotate production's key
    Given I made an agent token "ci" with `weft tokens create --name ci --project shop`
    When the agent runs `weft app-key rotate shop`
    Then the command fails with exit code 4
    And it says "reaches the previews of shop only"

  Scenario: An app's own key cannot rotate production's key
    Then the app's production key is refused with status 403 when it rotates shop's key
    And `weft app-key show shop` shows "was never rotated"

  Scenario: A promoted preview is sent its jobs with production's own key, which no preview holds
    Given I ran `weft deploy shop --branch feature/login`
    And the server took its next job
    When I promote deployment 2
    Then it prints "building feature/login again as production's"
    And production serves deployment 1
    When the server takes its next job
    And the server refreshes its routes
    Then production serves deployment 3
    When the app queues a job for "/api/email" with {"to":"ada"}
    And the server delivers its jobs
    Then the app was sent {"to":"ada"} at "/api/email" as "weft-jobs/1.0" with its own key
    And the app refuses a job sent with the previews' key
    And the app's preview key is refused with status 403 when it queues a job for shop
    And `weft app-key show shop` shows "holds the key now in use"

  Scenario: Production that runs a promoted preview comes to hold a rotated key
    Given I ran `weft deploy shop --branch feature/login`
    And the server took its next job
    And I promote deployment 2
    And the server took its next job
    When I run `weft app-key rotate shop`
    Then it prints "feature/login"
    When the server takes its next job
    And the server refreshes its routes
    And the app queues a job for "/api/email" with {"to":"ada"}
    And the server delivers its jobs
    Then the app was sent {"to":"ada"} at "/api/email" as "weft-jobs/1.0" with its own key
    And `weft app-key show shop` shows "holds the key now in use"

  Scenario: An app that served a promoted preview before this is told it holds the previews' key
    Given I ran `weft deploy shop --branch feature/login`
    And the server took its next job
    When production is pointed at deployment 2 itself, as before decision 0248
    Then `weft app-key show shop` shows "made as a preview, which holds the previews' key"
    And `weft app-key show shop` shows "weft promote shop"
    When I promote deployment 2
    And the server takes its next job
    Then `weft app-key show shop` shows "holds the key now in use"

  Scenario: It is told so too where production's key was rotated before
    Given I ran `weft deploy shop --branch feature/login`
    And the server took its next job
    And I ran `weft app-key rotate shop`
    When production is pointed at deployment 2 itself, as before decision 0248
    Then `weft app-key show shop` shows "made as a preview, which holds the previews' key"
    And `weft app-key show shop` shows "weft promote shop"

  Scenario: What it says to do for a folder's deploy names the folder, not the repository
    Given a folder holding an app whose message.txt says "from my laptop"
    When I run `weft deploy shop --folder .` in the folder
    And the server takes its next job
    And I run `weft app-key rotate shop`
    Then it prints "Until production is deployed again (`weft deploy shop --folder <folder>`), its app's key is refused."
    And `weft app-key show shop` shows "until production is deployed again (`weft deploy shop --folder <folder>`)"
    When I run `weft deploy shop --folder .` in the folder
    And the server takes its next job
    Then the router on that server answers "shop.weft.test/" with "from my laptop"
    And `weft app-key show shop` shows "holds the key now in use"
