Feature: What's running
  One noun: a project. Each deployment says what it runs, as its build found it, read-only (decision 0080): its site
  (the files the router serves, the framework's server or a web process, the image a Dockerfile builds, or a build
  output's routes), the functions a build output holds, its other processes, and its cron jobs. The dashboard lists
  production's beside the background jobs the app has queued.

  Background:
    Given the control plane is running

  Scenario: An app says it runs its web process, its worker and its cron
    Given I ran `weft projects create shop --repo acme/shop`
    And the repository acme/shop is an app with a worker "emails" and a cron calling "/api/nightly" on "0 3 * * *"
    And a server is connected
    And I ran `weft deploy shop`
    And the server took its next job
    When I run `weft deployments list shop`
    Then it prints "runs: a web process, `python3 server.py`"
    And it prints "runs: the worker emails, `python3 emails.py`"
    And it prints "runs: a cron calling /api/nightly at 0 3 * * *"

  Scenario: A static site says the router serves its files
    Given I ran `weft projects create site --repo acme/site`
    And the repository acme/site builds with "mkdir -p out && echo hello > out/index.html" into "out"
    And a server is connected
    And I ran `weft deploy site`
    And the server took its next job
    When I run `weft deployments list site --json`
    Then its first deployment runs files from "out"

  Scenario: A build output says which functions it holds
    Given I ran `weft projects create kit --repo acme/kit`
    And the repository acme/kit is a SvelteKit app built with its Vercel adapter
    And a server is connected
    And I ran `weft deploy kit`
    And the server took its next job
    When I run `weft deployments list kit`
    Then it prints "runs: a build output's routes, files and functions"
    And it prints "runs: the function fn"

  Scenario: A build that failed says nothing of what it would have run
    Given I ran `weft projects create shop --repo acme/shop`
    And the repository acme/shop builds with "exit 3"
    And a server is connected
    And I ran `weft deploy shop`
    And the server took its next job
    When I run `weft deployments list shop --json`
    Then its first deployment says nothing of what it runs
