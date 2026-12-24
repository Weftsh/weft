@browser
Feature: weft.sh: what its pages tell a browser to guard
  No other site shows a page of weft.sh inside its own, sends a form from it elsewhere, or is told more of where a
  visitor came from than the site's name. Production owns these in `.github/deploy/Caddyfile`; the local serve parses
  that file, and a deploy asks the live names for them (`verify-live.sh`).

  Scenario: Every page, and an address with no page, is sent with the same guard
    Then every page and "/no-such-page" are sent with these headers, once each:
      | Content-Security-Policy   | frame-ancestors 'none'; base-uri 'none'; object-src 'none'; form-action 'self' |
      | Referrer-Policy           | strict-origin-when-cross-origin                                                |
      | X-Content-Type-Options    | nosniff                                                                        |
      | Strict-Transport-Security | max-age=63072000                                                               |
