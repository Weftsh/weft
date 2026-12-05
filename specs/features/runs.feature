Feature: One-off commands
  A migration, a seed script or a one-time fix runs against an app as it is deployed: `weft run` runs a shell
  command once, on the server that runs the app, in a copy of its build with the variables it runs with, prints what
  the command prints, and exits with the command's own exit code (decision 0083). An app built from a Dockerfile runs
  it in its image, with the image's own shell. What it changes on disk is thrown away with the copy; the app goes on
  serving what it served.

  Background:
    Given the control plane is running
    And I ran `weft projects create shop --repo acme/shop`
    And the repository acme/shop is an app that answers "hello"

  Scenario: A command runs against production, with its variables, and prints what it printed
    Given I ran `weft env set shop DATABASE_URL postgres://db.internal/shop`
    And a server is connected
    And I ran `weft deploy shop`
    And the server took its next job
    And the server is waiting for work
    When I run `weft run shop "printenv DATABASE_URL > /dev/null && echo migrated 3 tables; ls server.py"`
    Then the command succeeds
    And it prints "migrated 3 tables"
    And it prints "server.py"

  Scenario: A command that fails exits with its own exit code
    Given a server is connected
    And I ran `weft deploy shop`
    And the server took its next job
    And the server is waiting for work
    When I run `weft run shop "echo nothing to migrate; exit 3"`
    Then the command fails with exit code 3
    And it prints "nothing to migrate"
    And `weft logs shop` shows "nothing to migrate" from "run"

  Scenario: What a command changes on disk never reaches the app
    Given a server is connected
    And I ran `weft deploy shop`
    And the server took its next job
    And the server is waiting for work
    And I ran `weft run shop "rm server.py Procfile"`
    When I run `weft run shop "ls server.py"`
    Then the command succeeds
    And the router on that server answers "shop.weft.test/" with "hello at /"

  Scenario: Its variables are redacted from what it prints
    Given I ran `weft env set shop STRIPE_KEY sk_live_abcdef123456`
    And a server is connected
    And I ran `weft deploy shop`
    And the server took its next job
    And the server is waiting for work
    When I run `weft run shop "echo the key is $STRIPE_KEY"`
    Then the command succeeds
    And it prints "the key is"
    And it does not print "sk_live_abcdef123456"

  Scenario: Coding agents start a run and read it to its end
    Given a server is connected
    And I ran `weft deploy shop`
    And the server took its next job
    And the server is waiting for work
    When I run `weft run shop "echo seeded" --json`
    Then the run it printed succeeded with exit code 0 and printed "seeded"

  Scenario: An app whose image has no shell says so rather than running the command
    Given the repository acme/shop is an app built from a Dockerfile that answers "Hello from the image"
    And a server is connected
    And I ran `weft deploy shop`
    And the server took its next job
    And the server is waiting for work
    When I run `weft run shop "ls"`
    Then the command fails with exit code 7
    And it says "the app's image has no /bin/sh to run the command with"

  Scenario: A run whose server goes quiet is failed and never run again
    Given a server is connected
    And I ran `weft deploy shop`
    And the server took its next job
    And I ran `weft run shop "echo once" --detach`
    When the server claims the run and goes quiet
    And two minutes pass
    And I run `weft runs get shop` with the run's id
    Then it prints "failed"
    And it prints "stopped responding"
    And the server is handed nothing more

  Scenario: There is nothing to run a command against before production's first deploy
    When I run `weft run shop "ls"`
    Then the command fails with exit code 5
    And it says "has no deployment in production"

  Scenario: A token for previews cannot run a command against production
    Given a server is connected
    And I ran `weft deploy shop`
    And the server took its next job
    And I made an agent token "claude" with `weft tokens create --name claude --project shop`
    When the agent runs `weft run shop "ls"`
    Then the command fails with exit code 4
    And it says "reaches the previews of shop only"
