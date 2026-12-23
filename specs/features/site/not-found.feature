@browser
Feature: weft.sh: an address with no page
  A visitor who follows an old link or mistypes an address is told so on a page of the site's own, with a way on.
  weft.sh answered them with an empty white page.

  Scenario: An address that does not exist answers 404, with a page that says so and leads on
    When a visitor opens "/no-such-page", which does not exist
    Then the answer is 404, with a page that says there is no such page
    And it leads to the home page, the docs and the tools
    And axe finds nothing wrong with it, and it fits, on a desktop and on a phone

  Scenario: No search engine or agent is sent to that page
    Then the page for an address that does not exist asks not to be indexed, and claims no address of its own
    And the sitemap lists every page but that one, and llms.txt does not name it

  Scenario: A hidden file is never served, and is not a page either
    Then "/.git/config" and "/docs/.env" answer a bare 404
