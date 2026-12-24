@browser
Feature: weft.sh: a look at what is deployed
  After every deploy the live pages are opened as a visitor opens them, photographed, and each one that is not as it
  should be is named (`web/site/tests/live.mjs`, `.github/workflows/live.yml`).

  Scenario: The look names each page that is broken, and what is wrong with it, and no other
    Given a site with a broken page and nothing at an unknown address, and a dashboard nobody is signed in to
    When what is deployed there is looked at
    Then the look fails, naming the broken page with each of its faults and the unknown address
    And it finds nothing wrong with the dashboard, whose refusals to somebody signed out are right
    And there is a picture of every page at both widths, and a sheet of each width's

  Scenario: An address that answers nothing is photographed once Chrome shows its own page for it, not before
    Given a site with a broken page and nothing at an unknown address, and a dashboard nobody is signed in to
    When the unknown address is opened and Chrome's own page for it is waited for
    Then Chrome's own page is there to photograph

  Scenario: The look asks a tool's API as itself, so no visitor's use is counted for it
    Given a site with a tool that calculates as its page opens
    When what is deployed there is looked at
    Then the look finds nothing wrong
    And every question the tool's API was asked came from "live-look"

  Scenario: A page whose look never ends is named like any other fault, and the others are looked at all the same
    Given a site with a page that never draws another frame, beside a good one
    When what is deployed there is looked at, with 5 seconds for each look
    Then the look fails, naming at both widths the page whose look did not end in 5 seconds, and no other
    And there is a picture of every other page at both widths, and a sheet of each width's

  Scenario: A page whose look did not end the first time is looked at once more, and that look counts
    Given a site with a page that draws no more frames the first time it is opened
    When what is deployed there is looked at, with 5 seconds for each look
    Then the look finds nothing wrong
    And it says which page it looked at twice, and at which width
