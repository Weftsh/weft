@browser
Feature: The dashboard: what a page asks for as it opens
  A page asks for everything it shows at once, beside the question of who is signed in, and asks for each thing
  once, whichever answer comes first (decision 0042, "Fast by construction"). So a page takes as long as its slowest
  answer, not as long as several after each other. The few reads that can only start later are listed with the reason
  in the steps (web/dashboard/tests/steps/page-reads.ts).

  Background:
    Given octocat is a member of the team
    And the team has a project "reads" from "acme/reads"
    When I open the dashboard
    And I sign in with GitHub as "octocat"

  Scenario: All a page reads is asked for before anything has answered
    When I open every page and every tab of "reads" by its address, and no answer comes until each has asked
    Then each had asked by then for all it reads

  Scenario: Nothing is asked for twice when who I am is answered last
    When I open every page and every tab of "reads" by its address, and who I am is the last answer to come
    Then none asked for anything twice

  Scenario: Nothing is asked for twice when who I am is answered first
    When I open every page and every tab of "reads" by its address, and who I am is the first answer to come
    Then none asked for anything twice

  Scenario: Nothing is asked for twice by a page that draws what I saw before
    When I open every page and every tab of "reads" by its address, and each draws what I saw before
    Then none asked for anything twice

  Scenario Outline: Whatever way I come back to <pages>, it asks again for what may have changed
    # Two projects, as the projects link to the networks from the second on.
    Given the team has a project "reads-too" from "acme/reads-too"
    When I leave <pages> as soon as it has drawn, and come back to each 3 seconds later
    Then each asked again for all that is its own, by the back button, by the forward button and by a link

    Examples:
      | pages                |
      | every page           |
      | every tab of "reads" |
      | every tab of my team |
