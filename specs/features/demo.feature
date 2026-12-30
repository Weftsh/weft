Feature: A demo team anyone may look at
  A control plane its operator turned the demo on for (`WEFT_DEMO=1`) has a demo team beside the real ones (decision
  2431). What it answers is made-up sample data, written in Weft's own code: it reads no team's data, and nothing in it
  can be changed. A browser is in the demo by a cookie that is no secret, as there is nothing behind it to keep. A
  control plane that did not turn it on has no demo.

  Scenario: The demo says what it is, and is refused a project's creation
    Given the control plane is running with its demo on
    When a browser in the demo asks who it is
    Then it is answered for the team "demo"
    And it is told "all of it is made-up sample data, and nothing in it can be changed"
    When a browser in the demo creates the project "shop"
    Then it is refused, and told "This is Weft's demo"
    And it is told where to sign in with GitHub
    When I run `weft projects list`
    Then it does not print "shop"

  Scenario: The demo's failed build says why it failed
    Given the control plane is running with its demo on
    When a browser in the demo looks for a project whose newest build failed
    Then the demo's project "blog" has the failed build
    When a browser in the demo reads that build's log
    Then the log ends in "the environment variable POSTS_API_URL is not set"

  Scenario: A control plane that did not turn it on has no demo
    Given the control plane is running with GitHub sign-in
    When a browser in the demo asks who it is
    Then it is told that it is not signed in
