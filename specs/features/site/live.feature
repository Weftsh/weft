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

  Scenario: A page Chrome gives no picture of the first time, or that does not finish loading, is looked at once more
    Given a site with a page that gives no picture the first time it is opened, and one that does not finish loading
    When what is deployed there is looked at, with 5 seconds to load a page and 5 for its picture
    Then the look finds nothing wrong
    And it says at once which page gave no picture and which did not finish loading, at which width, and nothing twice
    And it says where Chrome's threads stood when it gave no picture

  Scenario: A page that gives no picture twice, or never finishes loading, is named with that, and no other is
    Given a site with a page that never gives a picture and one that never finishes loading, beside a good one
    When what is deployed there is looked at, with 5 seconds to load a page and 5 for its picture
    Then the look fails, naming at both widths the page without a picture and the one that did not finish loading

  Scenario: What is wrong with a page counts the first time, though Chrome gives no picture of it
    Given a site with a page that says an error and gives no picture
    When what is deployed there is looked at, with 5 seconds to load a page and 5 for its picture
    Then the look fails, naming the error and the missing picture, and looked at no page twice

  Scenario: What is wrong with a page counts the first time, though its look then never ends
    Given a site with a page that says an error and then never draws another frame
    When what is deployed there is looked at, with 5 seconds for each look
    Then the look fails, naming the error and the look that did not end in 5 seconds, and looked at no page twice

  Scenario: Two looks at once on one machine both look at every page
    Given a site with a page that says an error and gives no picture
    When what is deployed there is looked at twice at once, with 5 seconds to load a page and 5 for its picture
    Then both looks fail, naming the error and the missing picture
    And each says where the threads of its own Chrome stood

  Scenario: A list of pages that gets no answer is asked for once more
    Given a site whose list of pages gives no answer the first time
    When what is deployed there is looked at
    Then the look finds nothing wrong
    And it says that it asked for the list once more

  Scenario: What is wrong with a page is said before the sheets are made, and a sheet that cannot be is no fault
    Given a site with a broken page, where no sheet of the desktop's pictures can be made
    When what is deployed there is looked at
    Then what is wrong with the broken page is said before the sheet that could not be made is named

  Scenario: A sheet that cannot be made leaves a site with nothing wrong as it is
    Given a site with nothing wrong, where no sheet of the desktop's pictures can be made
    When what is deployed there is looked at
    Then the look finds nothing wrong
    And it names the sheet that could not be made
