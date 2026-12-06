Feature: Cron jobs that run a command
  A cron in platform.json can run a command in place of calling a path, and a Procfile names one as a process whose
  name starts with `cron` and whose command starts with its schedule, as Piku reads it (decision 0095). At each time
  its schedule names (in UTC), the server that serves production runs the command once, as `weft run` would: in a
  throwaway copy of production's build, with production's variables. What it printed and how it ended are in the
  project's logs, from the process `cron`.

  Rule: The server that serves production runs each command cron at its times, once

    Background:
      Given the control plane is running
      And I ran `weft projects create shop --repo acme/shop`
      And I ran `weft env set shop SHOP_NAME Acme --environment production`

    Scenario: A cron in platform.json runs its command with production's variables
      Given the repository acme/shop is an app with a cron running "echo digest sent for $SHOP_NAME" on "0 8 * * *"
      And a server is connected
      And it is 07:59 UTC on the server
      And I ran `weft deploy shop`
      And the server took its next job
      When it is 08:00 UTC on the server
      And the server runs its crons
      Then `weft logs shop` shows "digest sent for Acme" from "cron"
      And `weft logs shop` shows "exited with code 0" from "cron"

    Scenario: A command cron waits for its time, and runs once
      Given the repository acme/shop is an app with a cron running "echo digest sent for $SHOP_NAME" on "0 8 * * *"
      And a server is connected
      And it is 07:59 UTC on the server
      And I ran `weft deploy shop`
      And the server took its next job
      When the server runs its crons
      Then `weft logs shop` shows nothing from "cron"
      When it is 08:00 UTC on the server
      And the server runs its crons
      And the server runs its crons
      Then `weft logs shop` shows "digest sent for Acme" from "cron" once

    Scenario: A Procfile's cron process runs on its schedule, and its web process serves as before
      Given the repository acme/shop is an app that answers "hello" with the Procfile line "cron-digest: 0 8 * * * echo digest sent for $SHOP_NAME"
      And a server is connected
      And it is 07:59 UTC on the server
      And I ran `weft deploy shop`
      And the server took its next job
      When it is 08:00 UTC on the server
      And the server runs its crons
      Then `weft logs shop` shows "digest sent for Acme" from "cron"
      And the router on that server answers "shop.weft.test/" with "hello at /"

    Scenario: A command cron that fails says how it ended, and what it removed stays in production
      Given the repository acme/shop is an app with a cron running "rm server.py; echo nothing to send; exit 3" on "0 8 * * *"
      And a server is connected
      And it is 07:59 UTC on the server
      And I ran `weft deploy shop`
      And the server took its next job
      When it is 08:00 UTC on the server
      And the server runs its crons
      Then `weft logs shop` shows "nothing to send" from "cron"
      And `weft logs shop` shows "exited with code 3" from "cron"
      And the router on that server answers "shop.weft.test/" with "hello at /"

    Scenario: Previews never run command crons
      Given the repository acme/shop is an app with a cron running "echo digest sent for $SHOP_NAME" on "0 8 * * *"
      And a server is connected
      And it is 07:59 UTC on the server
      And I ran `weft deploy shop --branch feature/login`
      And the server took its next job
      When it is 08:00 UTC on the server
      And the server runs its crons
      Then `weft logs shop` shows nothing from "cron"

    Scenario: A deployment lists the command its cron runs
      Given the repository acme/shop is an app with a cron running "echo digest sent for $SHOP_NAME" on "0 8 * * *"
      And a server is connected
      And it is 07:59 UTC on the server
      And I ran `weft deploy shop`
      And the server took its next job
      When I run `weft deployments list shop`
      Then it prints "runs: a cron running `echo digest sent for $SHOP_NAME` at 0 8 * * *"

  Rule: A Procfile names a cron as a process called cron-something whose command starts with its schedule

    Scenario: A Procfile's cron process is a schedule and a command, and a clock process named cron stays a worker
      Given its Procfile is
        """
        web: python3 server.py
        cron-digest: 0 8 * * * node digest.js --since yesterday
        cron: node clock.js
        """
      When Weft reads its deploy configuration
      Then there is a cron job running "node digest.js --since yesterday" on "0 8 * * *"
      And a worker named "cron" runs "node clock.js"

    Scenario: A Procfile cron whose schedule Weft cannot read stops the deploy, saying which line
      Given its Procfile is
        """
        web: python3 server.py
        cron-digest: 0 8 * * MON node digest.js
        """
      When Weft reads its deploy configuration
      Then reading it fails with "Procfile" and "line 2 gives `cron-digest` a schedule Weft cannot read"
