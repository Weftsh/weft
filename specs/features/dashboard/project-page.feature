@browser
Feature: The dashboard: a project's page before the project's answer
  Which project a page shows, and which of its tabs, is in the address. So the page shows both at once, and does not
  wait for the project's own answer: a member reads where they are and moves on to another tab meanwhile, and what
  is there stays where it is when the answer comes (decision 0042, "Fast by construction").

  Background:
    Given octocat is a member of the team

  Scenario: The name and the tabs are there before the project's answer, and the tabs work
    Given the team has a project "early" from "acme/early"
    And the "project" is slow to come
    When I open the project "early" signed in as "octocat", and it is still coming
    Then I see the heading "early"
    And the page leads back to the projects
    And the open tab is "Deployments"
    And one line says that "early" loads, which no screen reader is interrupted for
    And the tabs are "Deployments, Variables, Domains, Logs, Metrics, Access, Settings"
    And axe finds nothing wrong at desktop and phone widths
    And nothing scrolls sideways on a phone
    When I move to the tab "Variables"
    Then the open tab is "Variables"
    And one line says that "early" loads, which no screen reader is interrupted for
    And the page has asked for the "project" once
    When the "project" comes
    Then I see "acme/early"
    And I see "No variables yet"
    And I do not see "Loading early…"
    And the page has asked for the "project" once

  Scenario: The Jobs tab joins the row before the project's answer, once the project has a job
    Given the team has a project "early-jobs" from "acme/early-jobs"
    And "early-jobs" has two ready deployments of "main"
    And "early-jobs" queued a job for "/api/email" with "to=ada"
    And the "project" is slow to come
    And the "jobs list" is slow to come
    When I open the project "early-jobs" signed in as "octocat", and it is still coming
    Then the tabs are "Deployments, Variables, Domains, Logs, Metrics, Access, Settings"
    When the "jobs list" comes
    Then the tabs are "Deployments, Variables, Domains, Logs, Metrics, Jobs, Access, Settings"
    And one line says that "early-jobs" loads, which no screen reader is interrupted for

  Scenario: The Jobs tab is there at once when the address names it
    Given the team has a project "early-none" from "acme/early-none"
    And the "project" is slow to come
    And the "jobs list" is slow to come
    When I open the "jobs" tab of "early-none" signed in as "octocat", and it is still coming
    Then the open tab is "Jobs"

  Scenario: The name and the tabs go when the project is refused
    Given the "project" is slow to come
    When I open the project "nowhere" signed in as "octocat", and it is still coming
    Then I see the heading "nowhere"
    When the "project" comes
    Then I see "no project called nowhere"
    And the page shows neither the name "nowhere" nor its tabs

  Scenario: A project seen before shows its last answer at once, not that it loads
    Given the team has a project "early-seen" from "acme/early-seen"
    And the page's timers run as the scenario says
    When I open the project "early-seen" signed in as "octocat"
    And I go back to the projects
    # An answer asked for less than a second before is still the page's own (decision 0042), and it asks for none.
    And 2 seconds pass
    Given the "project" is slow to come
    When I open the project "early-seen" from the list
    Then the page asks for the "project"
    And I see "acme/early-seen"
    And I do not see "Loading early-seen…"

  Scenario: An address that names no project a team could have draws nothing of it
    When I open the dashboard
    And I sign in with GitHub as "octocat"
    And I follow an address that names the project "Call 555-0100 now"
    Then I see "Say which project: /project/?name=…"
    And the page shows neither the name "Call 555-0100 now" nor its tabs

  Scenario Outline: What is there stays where it is when the answer comes, at <width> pixels
    Given the team has a project "steady-<width>" from "acme/steady"
    And "steady-<width>" has two ready deployments of "main"
    And the window is <width> pixels wide
    And the "project" is slow to come
    And the "deployments list" is slow to come
    When I open the project "steady-<width>" signed in as "octocat", and it is still coming
    And the "project" comes
    Then I see "Loading deployments…"
    When the "deployments list" comes
    Then the line under the name takes at least <lines> lines
    And nothing on the page has jumped since it was first drawn

    Examples:
      | width | lines |
      | 1280  | 1     |
      | 375   | 3     |

  Scenario Outline: No tab jumps when the project's answer comes, at <width> pixels
    Given the team has a project "tabs-<width>" from "acme/a-repository-with-a-long-name" in "apps/storefront/web"
    And the project "tabs-<width>" is deployed
    And the window is <width> pixels wide
    When I open the project "tabs-<width>" signed in as "octocat"
    Then no tab of "tabs-<width>" jumps when the project comes late

    Examples:
      | width |
      | 1280  |
      | 375   |

  Scenario Outline: No tab jumps when the answer says the project was taken down, at <width> pixels
    Given the team has a project "gone-<width>" from "acme/gone"
    And the operator took "gone-<width>" down for "phishing"
    And the window is <width> pixels wide
    When I open the project "gone-<width>" signed in as "octocat"
    Then no tab of "gone-<width>" jumps when the project comes late

    Examples:
      | width |
      | 1280  |
      | 375   |

  Scenario Outline: No tab jumps when its code and answers come after the project, the <first> first, at <width> by <height> pixels
    Given the team has a project "new-<first>-<width>-<height>" from "acme/new"
    And the window is <width> by <height> pixels
    When I open the project "new-<first>-<width>-<height>" signed in as "octocat"
    Then no tab of "new-<first>-<width>-<height>" jumps when its code and answers come one by one after the project, the <first> first

    Examples:
      | width | height | first   |
      | 1280  | 844    | code    |
      | 1280  | 844    | answers |
      | 375   | 844    | code    |
      | 375   | 844    | answers |
      | 375   | 667    | answers |

  Scenario: A member stops a project, which says so until every server has ended it, and starts it again
    Given the team has a project "halt" from "acme/halt"
    And "halt" has two ready deployments of "main"
    When I open the settings of "halt" signed in as "octocat"
    Then the line "Stop project" says "All of it stops: production, previews, workers, crons and jobs. Variables, domains and deployments stay."
    And the header has production's address
    When I start stopping the project "halt"
    Then the dialog asks "Stop halt?"
    And the dialog says "Its visitors see that it is stopped, and a push does not start it. Start it again whenever you like.", and asks for no name
    And the dialog holds its words and its buttons, on a phone and on a desktop
    When I say yes to "Stop halt" with the keyboard
    Then the notice under the name says "halt is being stopped by octocat: srv_browser has not said yet that nothing of it runs"
    And a screen reader hears "halt is stopping"
    And the header says "acme/halt" and no more
    And the button of the line "Start project" has the focus
    When the server says that nothing of "halt" runs on it
    Then the notice under the name says "halt was stopped by octocat"
    And a screen reader hears "halt is stopped"
    When I press the button of the line "Start project"
    Then no notice says that it is stopped
    And a screen reader hears "halt is started"
    And the button of the line "Stop project" has the focus
    And the header has production's address
    When I go back to the projects
    Then the project "halt" says "Live"

  Scenario: The notice of a stopped project is on each of its tabs, reads well for everyone, and starts it
    Given the team has a project "rest" from "acme/rest"
    And "rest" has two ready deployments of "main"
    And "rest" is stopped
    And the server says that nothing of "rest" runs on it
    When I open the variables of "rest" signed in as "octocat"
    Then the notice under the name says "and nothing of it runs."
    And axe finds nothing wrong at desktop and phone widths
    And nothing scrolls sideways on a phone
    When I move to the tab "Domains"
    Then the notice under the name says "and nothing of it runs."
    When I press Start in the notice with the keyboard
    Then no notice says that it is stopped
    And a screen reader hears "rest is started"
    And whoever pressed it carries on before the tabs
    And the header has production's address

  Scenario: A deploy that is to start a stopped project is named, and starts it as it goes live
    Given the team has a project "mend" from "acme/mend"
    And "mend" has a ready deployment of "main"
    And "mend" has a ready deployment of "fix/typo"
    And "mend" is stopped
    When I open the project "mend" signed in as "octocat"
    Then the notice under the name says "mend is being stopped by"
    And no deployment shows an address
    And only the newest deployment offers to remove its preview
    When I deploy the branch "main"
    Then the notice under the name says "It starts once deployment"
    When I move to the tab "Variables"
    And I follow "See that deployment" in the notice
    Then the open tab is "Deployments"
    And I see "Starts mend once it is live"
    When a server builds every waiting deployment
    Then no notice says that it is stopped
    And the header has production's address
    And I do not see "Starts mend once it is live"

  Scenario: A stopped project that is taken down says that alone, and is not started
    Given the team has a project "both" from "acme/both"
    And "both" has two ready deployments of "main"
    And "both" is stopped
    And the operator took "both" down for "phishing"
    When I open the settings of "both" signed in as "octocat"
    Then I see "both was taken down by this control plane's operator: phishing."
    And no notice says that it is stopped
    When I press the button of the line "Start project"
    Then the line "Start project" is refused with "taken down by this control plane's operator: phishing"
    And the API says "both" is still stopped

  Scenario: The page of a project that stops stays, and says that it is old, when it cannot be read again
    Given the team has a project "ebb" from "acme/ebb"
    And "ebb" has a ready deployment of "main"
    And "ebb" is stopped
    And the page's timers run as the scenario says
    When I open the variables of "ebb" signed in as "octocat"
    And the "project" is slow to come
    And 3 seconds pass
    And the "project" is refused, saying "the database did not answer"
    Then "the database did not answer" is on the page once
    And I am told "This page is" old
    And I see "No variables yet"
    And the notice under the name says "ebb is being stopped by"

  Scenario Outline: No tab jumps when the answer says the project is stopped, at <width> pixels
    Given the team has a project "still-<width>" from "acme/still"
    And "still-<width>" is stopped
    And the window is <width> pixels wide
    When I open the project "still-<width>" signed in as "octocat"
    Then no tab of "still-<width>" jumps when the project comes late

    Examples:
      | width |
      | 1280  |
      | 375   |
