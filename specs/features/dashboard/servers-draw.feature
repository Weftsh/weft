@browser
Feature: The dashboard: the servers page fills from the top and holds still
  The list of servers is what the page is for, so it is drawn as soon as it is there and waits for nothing else. How
  tall a part will be is not known before its answer is in, so each part is drawn for the first time once everything
  above it is there: answered, refused (its error stands in its place), or so late that the page says so. Nothing then
  moves under a person's finger.

  Background:
    Given octocat is a member of the team

  Scenario: The list of servers is drawn before anything else has answered
    Given the servers page has 3 servers and 1 cloud account
    And the "cloud accounts" are slow to come
    And the "edge address" is slow to come
    And the "storage" is slow to come
    When I open the servers signed in as "octocat"
    Then the page has "servers", and not yet "cloud accounts, edge address, storage"

  Scenario: While the servers are late nothing stands under them, and one line says what loads
    Given the servers page has 3 servers and 1 cloud account
    And the "servers list" is slow to come
    When I open the servers signed in as "octocat", and they are still coming
    Then the page does not yet have "servers, cloud accounts, edge address, storage"
    And the one line that says it loads is "Loading servers…"
    When the "servers list" comes
    Then the page has "servers, cloud accounts, edge address, storage"

  Scenario Outline: What is above the late <late> is on the page, and what is below comes with it
    Given the servers page has 3 servers and 1 cloud account
    And the "<late>" is slow to come
    When I open the servers signed in as "octocat"
    Then the page has "<above>", and not yet "<rest>"
    When the "<late>" comes
    Then the page has "servers, cloud accounts, edge address, storage"

    Examples:
      | late           | above                                 | rest                                  |
      | cloud accounts | servers                               | cloud accounts, edge address, storage |
      | edge address   | servers, cloud accounts               | edge address, storage                 |
      | storage        | servers, cloud accounts, edge address | storage                               |

  Scenario Outline: The refused <refused> says why in its own place, and what is below is drawn
    Given the servers page has 3 servers and 1 cloud account
    And the "<refused>" is slow to come
    When I open the servers page as "octocat"
    And the page asks for the "<refused>"
    And the "<refused>" is refused, saying "the database did not answer"
    Then "the database did not answer" stands under "<above>" and over "<below>"

    Examples:
      | refused        | above          | below                                 |
      | servers list   | title          | cloud accounts, edge address, storage |
      | cloud accounts | servers        | storage                               |
      | edge address   | cloud accounts | storage                               |
      | storage        | edge address   |                                       |

  Scenario Outline: The <late> hold nothing back once they are 10 seconds late
    Given the page's timers run as the scenario says
    And the servers page has 3 servers and 1 cloud account
    And the "<late>" is slow to come
    When I open the servers page as "octocat"
    Then the page does not yet have "<below>"
    When 11 seconds pass
    Then the page has "<below>"

    Examples:
      | late           | below                                 |
      | servers list   | cloud accounts, edge address, storage |
      | cloud accounts | storage                               |
      | edge address   | storage                               |

  Scenario: With no cloud account, nothing waits for the edge address
    Given the servers page has 1 server and 0 cloud accounts
    And the "edge address" is slow to come
    When I open the servers signed in as "octocat"
    Then the page has "servers, storage"

  Scenario: "No servers yet" comes with the form that adds one, once it is known that it opens
    Given the servers page has 0 servers and 0 cloud accounts
    And the "cloud accounts" are slow to come
    When I open the servers signed in as "octocat", and they are still coming
    Then the page does not yet have "no servers, storage"
    And the one line that says it loads is "Loading servers…"
    When the "cloud accounts" come
    Then the form that adds a server is open
    And the page has "no servers, storage"

  Scenario: "No servers yet" stands without the form once the cloud accounts are refused
    Given the servers page has 0 servers and 0 cloud accounts
    And the "cloud accounts" are slow to come
    When I open the servers page as "octocat"
    And the page asks for the "cloud accounts"
    And the "cloud accounts" are refused, saying "the database did not answer"
    Then the page has "no servers, storage"
    And the "Add a server" form is closed

  Scenario: "No servers yet" waits 10 seconds for the cloud accounts, and the form still opens once they come
    Given the page's timers run as the scenario says
    And the servers page has 0 servers and 0 cloud accounts
    And the "cloud accounts" are slow to come
    When I open the servers signed in as "octocat", and they are still coming
    Then the page does not yet have "no servers, storage"
    When 11 seconds pass
    Then the page has "no servers, storage"
    And the "Add a server" form is closed
    When the "cloud accounts" come
    Then the form that adds a server is open
    And the page has "no servers, storage"

  Scenario: "No servers yet" waits for the form's code, and no longer than 10 seconds
    Given the page's timers run as the scenario says
    And the servers page has 0 servers and 0 cloud accounts
    And the code of the "form that adds a server" is slow to come
    When I open the servers signed in as "octocat", and they are still coming
    Then the page does not yet have "no servers, storage"
    And the "Add a server" form is closed
    When 11 seconds pass
    Then the page has "no servers, storage"
    When the code comes
    Then the form that adds a server is open

  Scenario: The page says that it did not load when the form's code cannot be fetched
    Given the servers page has 0 servers and 0 cloud accounts
    And the code of the "form that adds a server" cannot be fetched
    When I open the servers page as "octocat"
    Then I see "This page did not load"

  Scenario: The storage waits for the code of the cloud accounts, and no line says that it loads
    Given the servers page has 3 servers and 1 cloud account
    And the code of the "cloud accounts" is slow to come
    When I open the servers signed in as "octocat"
    Then the page has "servers", and not yet "cloud accounts, edge address, storage"
    When the code comes
    Then the page has "servers, cloud accounts, edge address, storage"

  Scenario: The list alone, and the whole page, read well for everyone
    Given the servers page has 3 servers and 1 cloud account
    And the "cloud accounts" are slow to come
    When I open the servers signed in as "octocat"
    Then axe finds nothing wrong at desktop and phone widths
    And nothing scrolls sideways on a phone
    When the "cloud accounts" come
    Then the page has "servers, cloud accounts, edge address, storage"
    And axe finds nothing wrong at desktop and phone widths

  Scenario Outline: Nothing jumps as the answers come: <servers> servers, <clouds> cloud accounts, the <late> last
    Given the servers page has <servers> servers and <clouds> cloud accounts
    When I sign in as "octocat" and open the servers at desktop and phone widths, the "<late>" coming last
    Then nothing on the servers page jumped

    Examples:
      | servers | clouds | late           |
      | 3       | 1      | servers list   |
      | 1       | 0      | servers list   |
      | 3       | 1      | cloud accounts |
      | 1       | 1      | cloud accounts |
      | 3       | 1      | edge address   |
      | 1       | 1      | edge address   |
      | 3       | 1      | storage        |
      | 0       | 0      | cloud accounts |
      | 0       | 0      | servers list   |
