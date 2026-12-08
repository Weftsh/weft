@browser
Feature: The dashboard runs only its own code
  Each page the control plane serves says, in its Content-Security-Policy, exactly which inline scripts it was built
  with, so a script slipped into a page (through a project's name, a log line, anything someone else wrote) does not
  run, and no other site can frame it (decision 0120). Every other scenario fails on anything the policy refuses.

  Scenario: A script slipped into a page does not run
    Given octocat is a member of the team
    When I open the dashboard
    And I sign in with GitHub as "octocat"
    And a script is slipped into the page
    Then the script does not run
    And the browser says the page's policy refused it
