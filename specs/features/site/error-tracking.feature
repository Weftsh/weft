# In one worker, one after another: the site with a key is built once for all of them.
@browser @mode:default
Feature: weft.sh: an error on a page reaches error tracking
  When one of the site's tools does not start, Weft hears of it. PostHog, which sends the errors, starts only once the
  page has loaded and the browser is idle, so that it never slows the first paint: what goes wrong before that is kept
  in memory until then. Here the real `posthog-js` runs, and what it sends goes to a stand-in for PostHog.

  Background:
    Given a site built with a key for PostHog, and a stand-in that keeps what PostHog is sent

  Scenario Outline: An error and a rejected promise are each sent once, before PostHog has started and after (<zone>)
    Given a visitor in the time zone "<zone>"
    When they open a page whose own script rejects a promise and then fails, and both happen again later
    Then these arrived once each, as errors of weft.sh
      | type           | message                       |
      | EarlyRejection | a promise the tool rejected   |
      | EarlyError     | the tool did not start        |
      | LateRejection  | a promise rejected afterwards |
      | LateError      | the tool failed afterwards    |

    Examples:
      | zone             |
      | America/New_York |
      | Europe/Berlin    |

  Scenario: An error that comes just as PostHog starts is sent once
    Given a visitor in the time zone "America/New_York"
    When they open a page where something fails while PostHog is fetched, as it starts and right after
    Then these arrived once each, as errors of weft.sh
      | type     | message                |
      | Fetching | while it was fetched   |
      | Starting | in the step it started |
      | Started  | right after it started |

  Scenario: What a visitor typed is not in the words of an early error either
    Given a visitor in the time zone "America/New_York"
    When they open a page whose own script fails over "https://weft.sh/tools/x?utm_source=news&domain=typed.example#typed-too"
    Then these arrived once each, as errors of weft.sh
      | type       | message                                         |
      | EarlyError | cannot read https://weft.sh/tools/x?utm_source=news |
    And nothing that arrived holds "typed"

  Scenario: Nothing is kept in the browser of a visitor from the EU for their early error
    Given a visitor in the time zone "Europe/Berlin"
    When they open a page whose own script fails over "nothing"
    Then these arrived once each, as errors of weft.sh
      | type       | message             |
      | EarlyError | cannot read nothing |
    And their browser keeps no cookie and nothing in its storage
