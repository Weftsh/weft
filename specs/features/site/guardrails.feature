@browser
Feature: weft.sh UI and API guardrails
  Permanent Playwright gates so raw browser-default buttons, broken live APIs, console errors and
  sideways scroll cannot ship on the marketing site or /tools/* (WEF-84). Nor what the first pictures of the live site
  showed: a header on two lines for whoever's fonts came late, words run into the code beside them, and a "Copy"
  stretched across the page. The guardrails the dashboard's tests share are held here too.

  Scenario: Every marketing and tools page keeps intentional buttons, clean APIs and no overflow
    When a visitor opens each marketing and tools page under the guardrails
    Then no visible button uses the browser's default face
    And no page puts the same button beside everything on it
    And no page request answered 4xx or 5xx
    And the console held no error and no page threw
    And no page scrolls sideways at the guardrail widths
    And no hero touches what is around it, and what is laid out side by side is so on a laptop
    And no visible prose holds a Markdown backtick
    And the header stands on one line, in the web fonts and in what stands in for them
    And what stands in for the web fonts takes the room they do, so no line breaks elsewhere
    And no word runs into the code or the link beside it
    And no button is stretched past its own words, but a plan's, which fills its column
    And everything a visitor taps by itself is at least 24 pixels each way

  Scenario: The guardrails see each fault on a page that has it, and none on a page set as it should be
    When a page is set with a header on two lines, words run together, a stretched button and small things to tap
    Then the guardrails name each of them
    And they find nothing on the same page set as it should be
