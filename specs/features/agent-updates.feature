Feature: Agents update themselves, in stages
  A control plane's servers run the release it names (`WEFT_RELEASE_VERSION`). Servers on another version move to
  it in stages: the canary first, then early, then all, each stage only once every server that took the release has
  run it for an hour. One that goes back from it, or says that apps stopped answering after it took it, halts the rollout
  for its team, those of several teams for everyone, as does `weft agents halt`, and the servers that took it go back to the version they ran before. A server takes only a
  release signed with Weft's own key (decision 0069).

  Background:
    Given the control plane is running and names release "1.4.0"

  Scenario: The canary takes a release first, and the next stage follows once it runs it
    Given 20 servers have called in on agent "1.3.0"
    When every server claims work
    Then 1 server is told to take release "1.4.0"
    And `weft agents rollout` says "1.4.0" is at the canary
    When the servers told to take it claim work on agent "1.4.0"
    And 59 minutes pass, every server claiming work
    Then no server is told to take release "1.4.0"
    And `weft agents rollout` says it waits as "1 server(s) in this stage have not run the release for an hour yet: it moves on in 1 minute at the earliest"
    When 1 minute passes, every server claiming work
    Then 1 server is told to take release "1.4.0"
    And `weft agents rollout` says "1.4.0" is at early
    And 2 servers have been told to take release "1.4.0"

  Scenario: A server installed on the release is not moved
    Given 1 server has called in on agent "1.4.0"
    When every server claims work
    Then no server is told to take release "1.4.0"

  Scenario: A server that cannot update itself is moved by what works on a server of its kind
    Given another server, srv_10, with 8192 MB calls in
    When I run `weft servers diagnose srv_10`
    Then the command succeeds
    And it prints "which it cannot take itself"
    And it prints "`weft servers create <provider>` makes a new server with the newest agent"
    And it does not print "weft servers install"
    When I run `weft agents rollout`
    Then the command succeeds
    And it prints "For a server connected over SSH, `weft servers rotate-key <server>`"
    And it prints "For one Weft made in a cloud account, `weft servers create <provider>`"

  Scenario: A server that goes back from the release halts the rollout, and the others that took it go back
    Given 300 servers have called in on agent "1.3.0"
    And every server has claimed work
    When one server told to take it claims work on agent "1.3.0", saying it went back from "1.4.0" because "it did not start"
    Then `weft agents rollout` says it halted because a server "did not run 1.4.0: it did not start"
    And a server that took it, claiming work on agent "1.4.0", is told to go back
    And a server that never took it is told nothing

  Scenario: A release that breaks apps stops at the first stage, and the servers that took it go back
    Given 300 servers have called in on agent "1.3.0"
    And every server has claimed work
    And the servers told to take it claim work on agent "1.4.0"
    When one server that took it claims work on agent "1.4.0", saying that 2 apps stopped answering
    Then that server is told to go back
    And a server that took it, claiming work on agent "1.4.0", is told to go back
    And `weft agents rollout` says it halted because a server "runs 1.4.0, but 2 app(s) that answered before it no longer do"
    And a server that never took it is told nothing

  Scenario: A team reads once which of its apps a release broke, and the operator how many
    Given 1 server has called in on agent "1.3.0"
    And I ran `weft projects create shop --repo acme/shop`
    And every server has claimed work
    And the servers told to take it claim work on agent "1.4.0"
    When one server that took it claims work on agent "1.4.0", saying that the app of shop stopped answering
    Then that server is told to go back
    And its team's activity log says once "srv_000 goes back to the Weft release it ran before 1.4.0"
    And its team's activity log says once "shop answered before it took 1.4.0, and has not for ten minutes since"
    When one server that took it claims work on agent "1.4.0", saying that the app of shop stopped answering
    Then its team's activity log says once "shop answered before it took 1.4.0, and has not for ten minutes since"
    And `weft agents rollout` says that 1 app stopped answering, and does not name shop

  Scenario: A release that breaks one team's apps goes back from that team's servers, and on to the others'
    Given 9 servers of 3 teams have called in on agent "1.3.0"
    And every server has claimed work
    And the servers told to take it claim work on agent "1.4.0"
    When one server that took it claims work on agent "1.4.0", saying that 1 app stopped answering
    Then that server is told to go back
    When 130 minutes pass, every server doing as it is told
    Then every server of its team runs agent "1.3.0"
    And every server of the other teams runs agent "1.4.0"

  Scenario: The kill switch halts a rollout, and servers that took it go back
    Given 20 servers have called in on agent "1.3.0"
    And every server has claimed work
    When I run `weft agents halt`
    Then `weft agents rollout` says it halted because it was "halted with `weft agents halt`"
    And a server that took it, claiming work on agent "1.4.0", is told to go back

  Scenario: Only the control plane's operator may halt a rollout
    Given 1 server has called in on agent "1.3.0"
    And I ran `weft projects create shop --repo acme/shop`
    And I made an agent token "claude" with `weft tokens create --name claude --project shop`
    When the agent runs `weft agents halt`
    Then the command fails with exit code 4
    And it says "only the control plane's operator"

  Scenario: A server takes a release signed with Weft's key, keeping the one it ran to go back to
    Given release "1.4.0" is published, signed with Weft's key
    When a server that updates itself connects
    Then it takes release "1.4.0" and stops for it to start
    And it keeps the release it ran before, to go back to
    And `weft agents rollout` says "1.4.0" is at the canary

  Scenario: A server refuses a release signed with any other key, and the rollout halts
    Given release "1.4.0" is published, signed with a key that is not Weft's
    When a server that updates itself connects
    Then `weft agents rollout` comes to say it halted because a server "is not signed with Weft's release key"
    And the server still runs the release it ran before, and keeps working
