Feature: Agents update themselves, in stages
  A control plane's servers run the release it names (`WEFT_RELEASE_VERSION`). Servers on another version move to
  it in stages: the canary first, then early, then all, each stage only once every server that took the release
  runs it. One that goes back from it halts the rollout, as does `weft agents halt`, and the servers that took it
  go back to the version they ran before. A server takes only a release signed with Weft's own key (decision 0069).

  Background:
    Given the control plane is running and names release "1.4.0"

  @pending
  Scenario: The canary takes a release first, and the next stage follows once it runs it
    Given 20 servers have called in on agent "1.3.0"
    When every server claims work
    Then 1 server is told to take release "1.4.0"
    And `weft agents rollout` says "1.4.0" is at the canary
    When the servers told to take it claim work on agent "1.4.0"
    And every server claims work
    Then `weft agents rollout` says "1.4.0" is at early
    And 2 servers have been told to take release "1.4.0"

  @pending
  Scenario: A server installed on the release is not moved
    Given 1 server has called in on agent "1.4.0"
    When every server claims work
    Then no server is told to take release "1.4.0"

  @pending
  Scenario: A server that goes back from the release halts the rollout, and the others that took it go back
    Given 300 servers have called in on agent "1.3.0"
    And every server has claimed work
    When one server told to take it claims work on agent "1.3.0", saying it went back from "1.4.0" because "it did not start"
    Then `weft agents rollout` says it halted because a server "went back from 1.4.0: it did not start"
    And a server that took it, claiming work on agent "1.4.0", is told to go back
    And a server that never took it is told nothing

  @pending
  Scenario: The kill switch halts a rollout, and servers that took it go back
    Given 20 servers have called in on agent "1.3.0"
    And every server has claimed work
    When I run `weft agents halt`
    Then `weft agents rollout` says it halted because it was "halted with `weft agents halt`"
    And a server that took it, claiming work on agent "1.4.0", is told to go back

  @pending
  Scenario: Only the control plane's operator may halt a rollout
    Given 1 server has called in on agent "1.3.0"
    And I ran `weft projects create shop --repo acme/shop`
    And I made an agent token "claude" with `weft tokens create --name claude --project shop`
    When the agent runs `weft agents halt`
    Then the command fails with exit code 4
    And it says "only the control plane's operator"
