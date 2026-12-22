@browser
Feature: weft.sh UI and API guardrails
  Permanent Playwright gates so raw browser-default buttons, broken live APIs, console errors and
  sideways scroll cannot ship on the marketing site or /tools/* (WEF-84).

  Scenario: Every marketing and tools page keeps intentional buttons, clean APIs and no overflow
    When a visitor opens each marketing and tools page under the guardrails
    Then no visible button uses the browser's default face
    And no page puts the same button beside everything on it
    And no page request answered 4xx or 5xx
    And the console held no error and no page threw
    And no page scrolls sideways at the guardrail widths
    And the header is one row on a laptop, whether or not its fonts arrived
    And no hero touches what is around it, and what is laid out side by side is so on a laptop
    And no visible prose holds a Markdown backtick
